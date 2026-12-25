//! `hooks github`: the repository webhook a trigger's URL needs, made and
//! removed with the signed-in `gh`, and a repository's webhooks with this
//! computer's told apart. Nothing is created or deleted without `--yes`:
//! without it, the command says what it would do.

use super::super::{Arguments, Error as Usage};
use crate::{
    Error, Result,
    github::{self, webhooks},
    hooks::address,
    settings::Settings,
    store::{Store, hooks::HookRow},
};
use serde::Serialize;
use serde_json::{Value, json};
use sheprd_automation::{Limits, Plan, Schedule, Source};
use sheprd_core_client::agent::Until;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// How long one `gh` call may take.
const GH_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// `add SCRIPT --trigger NAME [--repo O/R] [--yes]`
    Add {
        script: PathBuf,
        trigger: String,
        repo: Option<String>,
        yes: bool,
    },
    /// `remove SCRIPT --trigger NAME [--yes]`: the one `add` made.
    Remove {
        script: PathBuf,
        trigger: String,
        yes: bool,
    },
    /// `remove --repo O/R ID [--yes]`: any Sheprd webhook, as `list` shows.
    RemoveId { repo: String, id: u64, yes: bool },
    /// `list --repo O/R`
    List { repo: String },
}

pub(in crate::cli) fn parse(parsed: &mut Arguments) -> std::result::Result<Action, Usage> {
    let word = |at: usize, parsed: &Arguments| {
        parsed
            .positional
            .get(at)
            .map(|word| word.to_string_lossy().into_owned())
    };
    let repo = match parsed.repos.as_slice() {
        [] => None,
        [one] => Some(one.to_string_lossy().into_owned()),
        _ => return Err(Usage::Unexpected("--repo".into())),
    };
    let yes = parsed.yes;
    let script_target = |parsed: &mut Arguments| {
        parsed.extra(3)?;
        if parsed.positional.len() < 3 {
            return Err(Usage::Missing("script"));
        }
        let script = parsed.positional.pop().ok_or(Usage::Missing("script"))?;
        let trigger = parsed.trigger.take().ok_or(Usage::Missing("--trigger"))?;
        Ok::<_, Usage>((PathBuf::from(script), trigger))
    };
    Ok(match word(1, parsed).as_deref() {
        Some("add") => {
            let (script, trigger) = script_target(parsed)?;
            Action::Add {
                script,
                trigger,
                repo,
                yes,
            }
        }
        Some("remove") => match repo {
            Some(repo) => {
                parsed.extra(3)?;
                let id = word(2, parsed).ok_or(Usage::Missing("ID"))?;
                Action::RemoveId {
                    repo,
                    id: super::super::number("ID", &id)?,
                    yes,
                }
            }
            None => {
                let (script, trigger) = script_target(parsed)?;
                Action::Remove {
                    script,
                    trigger,
                    yes,
                }
            }
        },
        Some("list") => {
            parsed.extra(2)?;
            Action::List {
                repo: repo.ok_or(Usage::Missing("--repo"))?,
            }
        }
        Some(other) => return Err(Usage::Unexpected(other.to_owned())),
        None => return Err(Usage::Missing("add, remove or list")),
    })
}

pub(super) fn writes(action: &Action) -> bool {
    !matches!(action, Action::List { .. })
}

/// One webhook of a repository, as `list` tells it.
#[derive(Serialize)]
struct Row {
    id: u64,
    /// `this_computer`, `sheprd` (another computer's, or one reinstalled
    /// since) or `other`.
    owner: &'static str,
    /// The trigger it reaches, for this computer's.
    #[serde(skip_serializing_if = "Option::is_none")]
    trigger: Option<String>,
    /// The URL for Sheprd's; only the host for others'.
    url: String,
    events: Vec<String>,
    active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_response: Option<String>,
}

pub(super) fn answer(
    store: &Store,
    settings: &Settings,
    action: &Action,
    known: impl Fn(&Path) -> Result<String>,
) -> Result<(String, Value)> {
    let stop = AtomicBool::new(false);
    let until = || Until {
        deadline: Instant::now() + GH_TIMEOUT,
        stop: &stop,
    };
    let gh = settings.gh.as_deref();
    match action {
        Action::List { repo } => {
            let base = address::base().ok();
            let hooks = store.hooks()?;
            let rows = webhooks::list(gh, repo, until())?
                .into_iter()
                .map(|hook| classify(hook, base.as_deref(), &hooks))
                .collect::<Vec<_>>();
            let mut text = format!("Webhooks of {repo}:");
            if rows.is_empty() {
                text.push_str(" none.");
            }
            for row in &rows {
                let who = match (row.owner, &row.trigger) {
                    ("this_computer", Some(trigger)) => format!("this computer ({trigger})"),
                    ("this_computer", None) => "this computer (no trigger now)".to_owned(),
                    ("sheprd", _) => "Sheprd, another computer".to_owned(),
                    _ => "not Sheprd's".to_owned(),
                };
                text.push_str(&format!(
                    "\n  {}  {who}  {}{}",
                    row.id,
                    sheprd_automation::visible(&row.url),
                    row.last_response
                        .as_deref()
                        .map(|said| format!("  last: {}", sheprd_automation::visible(said)))
                        .unwrap_or_default()
                ));
            }
            if base.is_none() {
                text.push_str("\nThis computer's webhooks address is unknown: remote control is off or not ready.");
            }
            Ok((text, json!({ "repo": repo, "hooks": rows })))
        }
        Action::Add {
            script,
            trigger,
            repo,
            yes,
        } => {
            let path = known(script)?;
            let row = hook_row(store, &path, trigger, script)?;
            if let Some((repo, id)) = &row.github {
                let text = format!("{trigger} already has webhook {id} on {repo}.");
                return Ok((
                    text.clone(),
                    json!({ "ok": true, "message": text, "id": id }),
                ));
            }
            let (from_script, events) = trigger_github(&path, trigger)?;
            let slug = match repo.clone().or(from_script) {
                Some(slug) => slug,
                None => {
                    let checkout =
                        store
                            .script(&path)?
                            .and_then(|row| row.repo)
                            .ok_or_else(|| {
                                Error::Webhooks("name the repository with --repo OWNER/NAME".into())
                            })?;
                    let (owner, name) = github::repo_slug(Path::new(&checkout))?;
                    format!("{owner}/{name}")
                }
            };
            let base = address::base().map_err(|why| Error::Webhooks(why.to_string()))?;
            let url = format!("{base}{}", row.token);
            let adding = Adding {
                path: &path,
                trigger,
                secret: &row.secret,
                slug: &slug,
                events: &events,
                url: &url,
                yes: *yes,
            };
            add(store, gh, &adding, &until)
        }
        Action::Remove {
            script,
            trigger,
            yes,
        } => {
            let path = known(script)?;
            let row = hook_row(store, &path, trigger, script)?;
            let Some((slug, id)) = row.github else {
                return Err(Error::Webhooks(format!(
                    "{trigger} has no webhook recorded; `hooks github list --repo OWNER/NAME` shows a repository's"
                )));
            };
            remove(store, gh, &slug, id, *yes, &until)
        }
        Action::RemoveId { repo, id, yes } => {
            let hook = webhooks::list(gh, repo, until())?
                .into_iter()
                .find(|hook| hook.id == *id)
                .ok_or_else(|| Error::Webhooks(format!("{repo} has no webhook {id}")))?;
            if !address::sheprd_shaped(&hook.url) {
                return Err(Error::Webhooks(format!(
                    "webhook {id} of {repo} is not a Sheprd webhook; remove it on GitHub"
                )));
            }
            remove(store, gh, repo, *id, *yes, &until)
        }
    }
}

/// What `add` creates, once everything it needs is known.
pub(crate) struct Adding<'a> {
    pub path: &'a str,
    pub trigger: &'a str,
    pub secret: &'a str,
    pub slug: &'a str,
    pub events: &'a [String],
    pub url: &'a str,
    pub yes: bool,
}

/// Creates the webhook, or records one already pointing at the URL.
pub(crate) fn add<'a>(
    store: &Store,
    gh: Option<&Path>,
    adding: &Adding<'_>,
    until: &impl Fn() -> Until<'a>,
) -> Result<(String, Value)> {
    let Adding {
        path,
        trigger,
        secret,
        slug,
        events,
        url,
        yes,
    } = *adding;

    // One already pointing here, say made by hand: record it, add none.
    if let Some(found) = webhooks::list(gh, slug, until())?
        .into_iter()
        .find(|hook| hook.url == url)
    {
        store.set_hook_github(path, trigger, Some((slug, found.id)))?;
        let text = format!(
            "{slug} already sends to {trigger}: webhook {}; recorded it.",
            found.id
        );
        return Ok((
            text.clone(),
            json!({ "ok": true, "message": text, "id": found.id }),
        ));
    }
    let events_text = if events.is_empty() {
        "every event".to_owned()
    } else {
        events.join(", ")
    };
    if !yes {
        let text = format!(
            "Would create a webhook on {slug}:\n  url     {url}\n  events  {events_text}\n  content application/json, signed with {trigger}'s secret\nNothing created. Run again with --yes to create it."
        );
        return Ok((
            text.clone(),
            json!({ "ok": true, "created": false, "repo": slug, "url": url, "events": events }),
        ));
    }
    let body = webhooks::create_body(url, secret, events);
    let id = webhooks::create(gh, slug, &body, until())?;
    store.set_hook_github(path, trigger, Some((slug, id)))?;
    let text = format!(
        "Created webhook {id} on {slug} for {trigger} ({events_text}). GitHub sends a ping now; `hooks show` lists it once it arrives."
    );
    Ok((
        text.clone(),
        json!({ "ok": true, "created": true, "message": text, "repo": slug, "id": id }),
    ))
}

fn remove<'a>(
    store: &Store,
    gh: Option<&Path>,
    slug: &str,
    id: u64,
    yes: bool,
    until: &impl Fn() -> Until<'a>,
) -> Result<(String, Value)> {
    if !yes {
        let text = format!(
            "Would delete webhook {id} of {slug}; GitHub then stops sending to it.\nNothing deleted. Run again with --yes to delete it."
        );
        return Ok((
            text.clone(),
            json!({ "ok": true, "deleted": false, "message": text }),
        ));
    }
    match webhooks::delete(gh, slug, id, until()) {
        Ok(()) => {}
        // Gone already, say deleted on GitHub: only the record is left.
        Err(github::Error::Command { message, .. }) if message.contains("HTTP 404") => {}
        Err(error) => return Err(error.into()),
    }
    for row in store.hooks()? {
        if row
            .github
            .as_ref()
            .is_some_and(|(repo, known)| repo == slug && *known == id)
        {
            store.set_hook_github(&row.path, &row.name, None)?;
        }
    }
    let text = format!("Deleted webhook {id} of {slug}.");
    Ok((
        text.clone(),
        json!({ "ok": true, "deleted": true, "message": text }),
    ))
}

fn hook_row(store: &Store, path: &str, trigger: &str, script: &Path) -> Result<HookRow> {
    store
        .hooks()?
        .into_iter()
        .find(|row| row.path == path && row.name == trigger)
        .ok_or_else(|| Error::NoHook(format!("{} --trigger {trigger}", script.display())))
}

/// The trigger's `github` repository and events, from the script as it is now.
fn trigger_github(path: &str, trigger: &str) -> Result<(Option<String>, Vec<String>)> {
    let plan = Plan::build(&Source::read(Path::new(path))?, Limits::default())?;
    plan.triggers
        .iter()
        .find_map(|found| match &found.schedule {
            Schedule::Webhook(webhook) if found.name.as_deref() == Some(trigger) => {
                Some((webhook.repo.clone(), webhook.events.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| Error::Webhooks(format!("the script has no on_webhook trigger {trigger}")))
}

fn classify(hook: webhooks::RepoHook, base: Option<&str>, ours: &[HookRow]) -> Row {
    let mine = base.is_some_and(|base| address::ours(&hook.url, base));
    let (owner, trigger, url) = if mine {
        let token = base
            .and_then(|base| hook.url.strip_prefix(base))
            .unwrap_or_default();
        let trigger = ours
            .iter()
            .find(|row| row.token == token)
            .map(|row| row.name.clone());
        ("this_computer", trigger, hook.url.clone())
    } else if address::sheprd_shaped(&hook.url) {
        ("sheprd", None, hook.url.clone())
    } else {
        ("other", None, host_of(&hook.url))
    };
    Row {
        id: hook.id,
        owner,
        trigger,
        url,
        events: hook.events,
        active: hook.active,
        last_response: hook.last_response,
    }
}

/// Only the host of a URL that is not Sheprd's: its path may hold a secret.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_webhooks_show_only_their_host() {
        assert_eq!(
            host_of("https://ci.example.com/hook?key=secret"),
            "ci.example.com"
        );
        assert_eq!(host_of("ci.example.com/x"), "ci.example.com");
    }

    #[test]
    fn a_repositorys_webhooks_are_told_apart() {
        let base = "https://abc.host.zone.test/h/";
        let token = "t".repeat(43);
        let ours = [HookRow {
            path: "/s.luau".into(),
            name: "main-ci".into(),
            token: token.clone(),
            secret: "s".into(),
            created_at: 0,
            github: None,
        }];
        let hook = |id, url: &str| webhooks::RepoHook {
            id,
            url: url.into(),
            events: vec![],
            active: true,
            last_response: None,
        };
        let mine = classify(hook(1, &format!("{base}{token}")), Some(base), &ours);
        assert_eq!(
            (mine.owner, mine.trigger.as_deref()),
            ("this_computer", Some("main-ci"))
        );
        let other_computer = classify(
            hook(2, &format!("https://xyz.other.test/h/{}", "u".repeat(43))),
            Some(base),
            &ours,
        );
        assert_eq!(other_computer.owner, "sheprd");
        let foreign = classify(
            hook(3, "https://ci.example.com/hook?key=secret"),
            Some(base),
            &ours,
        );
        assert_eq!(
            (foreign.owner, foreign.url.as_str()),
            ("other", "ci.example.com")
        );
    }
}
