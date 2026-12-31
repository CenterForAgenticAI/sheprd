//! A repository's webhooks through the signed-in `gh` (`docs/webhooks-plan.md`):
//! creating and deleting the one a trigger's URL needs, listing them,
//! asking GitHub to deliver failed ones again, and GitHub's hook addresses.
//! Request bodies go to `gh` on stdin, so a secret never shows in a
//! process list.

use super::{Error, Keep, Result, check_until, drain, find_gh};
use serde_json::{Value, json};
use sheprd_chat_protocol::github_calls;
use sheprd_core_client::agent::Until;
#[cfg(any(unix, test))]
use std::collections::HashSet;
use std::{io::Write, path::Path, process::Stdio, thread};

#[cfg(unix)]
/// GitHub's own limit on the deliveries one listing returns.
const PAGE: u32 = 100;
#[cfg(any(unix, test))]
/// How far back failed deliveries are asked for again.
pub const CATCH_UP_SECONDS: i64 = 24 * 3_600;
#[cfg(any(unix, test))]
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
    let stdout = call(gh, method, path, &[], body, until)?;
    if stdout.trim_ascii().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&stdout)?)
}

/// What `gh api` printed, given `options` too. Logged beside every other call
/// this computer's programs make, as they share the account's allowance.
fn call(
    gh: Option<&Path>,
    method: &str,
    path: &str,
    options: &[&str],
    body: Option<&Value>,
    until: Until<'_>,
) -> Result<Vec<u8>> {
    let answer = run(gh, method, path, options, body, until);
    match &answer {
        Ok(_) => github_calls::record_gh_rest("webhooks", None),
        Err(Error::Command { message, .. }) => {
            github_calls::record_gh_rest("webhooks", Some(message));
        }
        // GitHub was not asked, or nobody knows.
        Err(_) => {}
    }
    answer
}

fn run(
    gh: Option<&Path>,
    method: &str,
    path: &str,
    options: &[&str],
    body: Option<&Value>,
    until: Until<'_>,
) -> Result<Vec<u8>> {
    check_until(until)?;
    let program = find_gh(gh);
    let mut args = vec!["api", "--method", method, path];
    args.extend(options);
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
    Ok(stdout)
}

/// One of a repository's webhooks. Its URL may hold a secret when it is not
/// Sheprd's: show only its host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoHook {
    pub id: u64,
    pub url: String,
    pub events: Vec<String>,
    pub active: bool,
    /// What GitHub last got back, as it says it (`OK`, `Invalid HTTP Response: 503`).
    pub last_response: Option<String>,
    /// Sends signed JSON over checked TLS, as [`create_body`] asks.
    pub signed_json: bool,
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
                signed_json: hook.pointer("/config/content_type") == Some(&json!("json"))
                    && matches!(
                        hook.pointer("/config/insecure_ssl"),
                        Some(Value::String(off)) if off == "0"
                    )
                    // GitHub masks the secret, but says whether there is one.
                    && hook
                        .pointer("/config/secret")
                        .and_then(Value::as_str)
                        .is_some_and(|secret| !secret.is_empty()),
            })
        })
        .collect()
}

/// The most webhooks one [`list`] reads. GitHub allows 20 per event.
pub const LISTED: usize = 100;

pub fn list(gh: Option<&Path>, slug: &str, until: Until<'_>) -> Result<Vec<RepoHook>> {
    let body = api(
        gh,
        "GET",
        &format!("repos/{slug}/hooks?per_page={LISTED}"),
        None,
        until,
    )?;
    Ok(parse_hooks(&body))
}

/// The events to name to GitHub: every one when `events` is empty.
fn events_or_all(events: &[String]) -> Vec<String> {
    if events.is_empty() {
        vec!["*".to_owned()]
    } else {
        events.to_vec()
    }
}

/// Where a webhook sends and how it signs. GitHub replaces the whole of it,
/// so an update that left the secret out would remove it.
fn config(url: &str, secret: &str) -> Value {
    json!({
        "url": url,
        "content_type": "json",
        "secret": secret,
        "insecure_ssl": "0",
    })
}

/// The body that creates a webhook sending `events` to `url`, signed with
/// `secret`; every event when `events` is empty.
pub fn create_body(url: &str, secret: &str, events: &[String]) -> Value {
    json!({
        "name": "web",
        "active": true,
        "events": events_or_all(events),
        "config": config(url, secret),
    })
}

/// The body that brings a webhook in line with what [`create_body`] makes.
pub fn repair_body(url: &str, secret: &str, events: &[String]) -> Value {
    json!({
        "active": true,
        "events": events_or_all(events),
        "config": config(url, secret),
    })
}

/// The body that moves a webhook to a new URL and secret, leaving the rest.
pub fn rotate_body(url: &str, secret: &str) -> Value {
    json!({ "config": config(url, secret) })
}

impl RepoHook {
    /// What differs from the webhook [`create_body`] makes; whether the
    /// secret is the right one, GitHub never says.
    pub fn differs(&self, url: &str, events: &[String]) -> Vec<&'static str> {
        let set = |events: &[String]| {
            events
                .iter()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
        };
        [
            (self.url != url, "its URL is an old one"),
            (
                set(&self.events) != set(&events_or_all(events)),
                "it sends other events",
            ),
            (!self.active, "it is turned off"),
            (!self.signed_json, "it does not send signed JSON"),
        ]
        .into_iter()
        .filter_map(|(differs, why)| differs.then_some(why))
        .collect()
    }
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

/// Changes webhook `id` in place, so its id and delivery history stay.
pub fn update(
    gh: Option<&Path>,
    slug: &str,
    id: u64,
    body: &Value,
    until: Until<'_>,
) -> Result<()> {
    api(
        gh,
        "PATCH",
        &format!("repos/{slug}/hooks/{id}"),
        Some(body),
        until,
    )
    .map(|_| ())
}

/// Whether `gh` said the repository has no such webhook.
pub fn is_gone(error: &Error) -> bool {
    matches!(error, Error::Command { message, .. } if message.contains("HTTP 404"))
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

#[cfg(any(unix, test))]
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
    /// `X-GitHub-Event`.
    pub event: String,
}

#[cfg(any(unix, test))]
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
                event: sent
                    .get("event")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

/// A page of the deliveries GitHub made, newest first, and the cursor of the
/// next; the first page without a `cursor`.
#[cfg(unix)]
pub fn deliveries(
    gh: Option<&Path>,
    slug: &str,
    hook: u64,
    cursor: Option<&str>,
    until: Until<'_>,
) -> Result<(Vec<Sent>, Option<String>)> {
    let mut path = format!("repos/{slug}/hooks/{hook}/deliveries?per_page={PAGE}");
    if let Some(cursor) = cursor {
        path.push_str("&cursor=");
        path.push_str(cursor);
    }
    let printed = call(gh, "GET", &path, &["--include"], None, until)?;
    let (headers, body) = split_headers(&printed);
    let sent = parse_deliveries(&serde_json::from_slice(body)?);
    Ok((sent, next_cursor(&String::from_utf8_lossy(headers))))
}

/// The headers `gh api --include` prints, and the body after the blank line.
#[cfg(any(unix, test))]
fn split_headers(printed: &[u8]) -> (&[u8], &[u8]) {
    let blank = b"\r\n\r\n";
    printed
        .windows(blank.len())
        .position(|bytes| bytes == blank)
        .map_or((&[], printed), |at| {
            (&printed[..at], &printed[at + blank.len()..])
        })
}

/// The `cursor` of the `Link` header's next page.
#[cfg(any(unix, test))]
fn next_cursor(headers: &str) -> Option<String> {
    let links = headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("link").then_some(value)
    })?;
    let next = links
        .split(',')
        .find(|link| link.contains("rel=\"next\""))?;
    let url = next.split_once('<')?.1.split_once('>')?.0;
    let cursor = url
        .split_once('?')?
        .1
        .split('&')
        .find_map(|pair| pair.strip_prefix("cursor="))?;
    // It goes into the next request's path as it is.
    (!cursor.is_empty()
        && cursor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.%=".contains(&b)))
    .then(|| cursor.to_owned())
}

#[cfg(unix)]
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

/// Whether GitHub answered `error` about the one delivery it was asked for,
/// so that another may still go: not about the account, and not for want of
/// a connection.
#[cfg(any(unix, test))]
pub fn refused_alone(error: &Error) -> bool {
    matches!(error, Error::Command { message, .. }
        if message.contains("(HTTP ")
            && !["(HTTP 401)", "(HTTP 403)", "(HTTP 429)"]
                .iter()
                .any(|account| message.contains(account))
            && !github_calls::is_refusal(message))
}

/// Whether an answer of `code` means the delivery never reached this computer
/// or was more than it could take.
#[cfg(any(unix, test))]
pub fn lost(code: u16) -> bool {
    matches!(code, 0 | 429 | 502 | 503 | 504)
}

#[cfg(any(unix, test))]
/// The deliveries to ask for again: those that never reached this
/// computer (no connection, or an answer of 502 to 504 from remote control)
/// or found its queue full (429)
/// in the last [`CATCH_UP_SECONDS`], once per GUID, when no attempt with that
/// GUID got through and `known` has not seen it; the newest attempt of
/// each, at most [`MAX_REDELIVERIES`].
pub fn to_redeliver(sent: &[Sent], now: i64, known: impl Fn(&str) -> bool) -> Vec<(u64, String)> {
    let through: HashSet<&str> = sent
        .iter()
        .filter(|one| !lost(one.status_code))
        .map(|one| one.guid.as_str())
        .collect();
    let mut picked: Vec<&Sent> = Vec::new();
    for one in sent {
        // `known` reads the store, so it is asked last.
        if one.delivered_at < now - CATCH_UP_SECONDS
            || through.contains(one.guid.as_str())
            || known(&one.guid)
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

#[cfg(unix)]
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
