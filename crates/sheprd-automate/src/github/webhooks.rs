//! A repository's webhooks through the signed-in `gh` (`docs/webhooks-plan.md`):
//! creating and deleting the one a trigger's URL needs, listing them,
//! asking GitHub to deliver failed ones again, and GitHub's hook addresses.
//! Request bodies go to `gh` on stdin, so a secret never shows in a
//! process list.

use super::{Error, Keep, Result, check_until, drain, find_gh};
use serde::Serialize;
use serde_json::{Value, json};
use sheprd_core_client::agent::Until;
use std::{io::Write, path::Path, process::Stdio, thread};

/// GitHub's own limit on the deliveries one listing returns.
const PAGE: u32 = 100;
/// How far back failed deliveries are asked for again.
pub const CATCH_UP_SECONDS: i64 = 24 * 3_600;
/// At most this many redeliveries per hook per catch-up.
pub const MAX_REDELIVERIES: usize = 100;

/// Calls `gh api` with `method`, sending `body` as JSON on stdin.
pub fn api(
    gh: Option<&Path>,
    method: &str,
    path: &str,
    body: Option<&Value>,
    until: Until<'_>,
) -> Result<Value> {
    check_until(until)?;
    let program = find_gh(gh);
    let mut args = vec!["api", "--method", method, path];
    if body.is_some() {
        args.extend(["--input", "-"]);
    }
    let mut child = sheprd_client::new_command(&program)
        .args(&args)
        .stdin(if body.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Launch {
            program: program.clone(),
            source,
        })?;
    if let (Some(body), Some(mut stdin)) = (body, child.stdin.take()) {
        let bytes = serde_json::to_vec(body)?;
        // Written from a thread, so a `gh` that stops reading cannot block us.
        thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        });
    }
    let stdout = drain(child.stdout.take(), Keep::Start);
    let stderr = drain(child.stderr.take(), Keep::Start);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|source| Error::Launch {
            program: program.clone(),
            source,
        })? {
            break status;
        }
        if let Err(error) = check_until(until) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        thread::sleep(super::POLL);
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    if !status.success() {
        let said = if stderr.trim_ascii().is_empty() {
            &stdout
        } else {
            &stderr
        };
        return Err(Error::Command {
            command: format!("gh api --method {method} {path}"),
            message: String::from_utf8_lossy(said).trim().to_owned(),
        });
    }
    if stdout.trim_ascii().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&stdout)?)
}

/// One of a repository's webhooks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RepoHook {
    pub id: u64,
    pub url: String,
    pub events: Vec<String>,
    pub active: bool,
    /// What GitHub last got back, as it says it (`OK`, `Invalid HTTP Response: 503`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_response: Option<String>,
}

pub fn parse_hooks(body: &Value) -> Vec<RepoHook> {
    body.as_array()
        .into_iter()
        .flatten()
        .filter_map(|hook| {
            Some(RepoHook {
                id: hook.get("id")?.as_u64()?,
                url: hook
                    .pointer("/config/url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                events: hook
                    .get("events")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                active: hook.get("active").and_then(Value::as_bool).unwrap_or(false),
                last_response: hook
                    .pointer("/last_response/message")
                    .and_then(Value::as_str)
                    .filter(|message| !message.is_empty())
                    .map(str::to_owned),
            })
        })
        .collect()
}

pub fn list(gh: Option<&Path>, slug: &str, until: Until<'_>) -> Result<Vec<RepoHook>> {
    let body = api(
        gh,
        "GET",
        &format!("repos/{slug}/hooks?per_page=100"),
        None,
        until,
    )?;
    Ok(parse_hooks(&body))
}

/// The body that creates a webhook sending `events` to `url`, signed with
/// `secret`; every event when `events` is empty.
pub fn create_body(url: &str, secret: &str, events: &[String]) -> Value {
    let events = if events.is_empty() {
        vec!["*".to_owned()]
    } else {
        events.to_vec()
    };
    json!({
        "name": "web",
        "active": true,
        "events": events,
        "config": {
            "url": url,
            "content_type": "json",
            "secret": secret,
            "insecure_ssl": "0",
        },
    })
}

/// Creates the webhook; GitHub's id for it.
pub fn create(gh: Option<&Path>, slug: &str, body: &Value, until: Until<'_>) -> Result<u64> {
    let made = api(
        gh,
        "POST",
        &format!("repos/{slug}/hooks"),
        Some(body),
        until,
    )?;
    made.get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::Command {
            command: format!("gh api --method POST repos/{slug}/hooks"),
            message: "GitHub answered without a hook id".to_owned(),
        })
}

pub fn delete(gh: Option<&Path>, slug: &str, id: u64, until: Until<'_>) -> Result<()> {
    api(
        gh,
        "DELETE",
        &format!("repos/{slug}/hooks/{id}"),
        None,
        until,
    )
    .map(|_| ())
}

/// One delivery GitHub made, as its delivery list gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub id: u64,
    /// `X-GitHub-Delivery`; redeliveries keep the first one's.
    pub guid: String,
    /// Seconds since the Unix epoch.
    pub delivered_at: i64,
    /// What our side answered; 0 when GitHub could not connect.
    pub status_code: u16,
}

pub fn parse_deliveries(body: &Value) -> Vec<Sent> {
    body.as_array()
        .into_iter()
        .flatten()
        .filter_map(|sent| {
            Some(Sent {
                id: sent.get("id")?.as_u64()?,
                guid: sent.get("guid")?.as_str()?.to_owned(),
                delivered_at: sent
                    .get("delivered_at")?
                    .as_str()?
                    .parse::<jiff::Timestamp>()
                    .ok()?
                    .as_second(),
                status_code: u16::try_from(sent.get("status_code")?.as_u64()?).ok()?,
            })
        })
        .collect()
}

pub fn deliveries(gh: Option<&Path>, slug: &str, hook: u64, until: Until<'_>) -> Result<Vec<Sent>> {
    let body = api(
        gh,
        "GET",
        &format!("repos/{slug}/hooks/{hook}/deliveries?per_page={PAGE}"),
        None,
        until,
    )?;
    Ok(parse_deliveries(&body))
}

pub fn redeliver(
    gh: Option<&Path>,
    slug: &str,
    hook: u64,
    delivery: u64,
    until: Until<'_>,
) -> Result<()> {
    api(
        gh,
        "POST",
        &format!("repos/{slug}/hooks/{hook}/deliveries/{delivery}/attempts"),
        None,
        until,
    )
    .map(|_| ())
}

/// The deliveries to ask for again: those that never reached this
/// computer (no connection, or an answer of 502 or 503 from remote control)
/// in the last [`CATCH_UP_SECONDS`], once per GUID, when no attempt with that
/// GUID got through and `known` has not seen it; the newest attempt of
/// each, at most [`MAX_REDELIVERIES`].
pub fn to_redeliver(sent: &[Sent], now: i64, known: impl Fn(&str) -> bool) -> Vec<(u64, String)> {
    let lost = |code: u16| code == 0 || code == 502 || code == 503 || code == 504;
    let mut picked: Vec<&Sent> = Vec::new();
    for one in sent {
        if one.delivered_at < now - CATCH_UP_SECONDS || known(&one.guid) {
            continue;
        }
        if sent
            .iter()
            .any(|other| other.guid == one.guid && !lost(other.status_code))
        {
            continue;
        }
        match picked.iter_mut().find(|known| known.guid == one.guid) {
            Some(slot) if slot.delivered_at < one.delivered_at => *slot = one,
            Some(_) => {}
            None => picked.push(one),
        }
    }
    picked.sort_by_key(|one| one.delivered_at);
    picked
        .into_iter()
        .take(MAX_REDELIVERIES)
        .map(|one| (one.id, one.guid.clone()))
        .collect()
}

/// GitHub's webhook source blocks (`GET /meta`, `hooks`).
pub fn hook_ranges(gh: Option<&Path>, until: Until<'_>) -> Result<Vec<String>> {
    let meta = api(gh, "GET", "meta", None, until)?;
    Ok(meta
        .get("hooks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}

#[cfg(test)]
#[path = "webhooks_tests.rs"]
mod tests;
