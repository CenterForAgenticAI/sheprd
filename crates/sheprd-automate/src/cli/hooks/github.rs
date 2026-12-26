//! `hooks github`: the repository webhook a trigger's URL needs, made and
//! removed with the signed-in `gh`, and a repository's webhooks with this
//! computer's told apart. Nothing is created or deleted without `--yes`:
//! without it, the command says what it would do.

use super::super::{Arguments, Error as Usage};
use crate::{
    Error, Result,
    github::{self, webhooks},
    hooks::address::{self, Known, Owner},
    settings::Settings,
    store::{Store, hooks::HookRow},
};
use serde_json::{Value, json};
use sheprd_automation::{
    Limits, Plan, Schedule, Source,
    report::{RepoWebhook, RepoWebhooks, WebhookOwner},
};
use sheprd_core_client::agent::Until;
use sheprd_remote_control::hooks::PATH_PREFIX;
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// How long one `gh` call may take.
pub(super) const GH_TIMEOUT: Duration = Duration::from_secs(60);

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

/// Whose `row` is, in words.
fn who(row: &RepoWebhook) -> String {
    match row.owner {
        WebhookOwner::ThisComputer => {
            let trigger = row.trigger.as_deref().unwrap_or("no trigger now");
            let stale = if row.out_of_date { ", old URL" } else { "" };
            format!(
                "this computer ({}{stale})",
                sheprd_automation::visible(trigger)
            )
        }
        WebhookOwner::Fleet => {
            let state = match (row.connected, row.offline_since) {
                (Some(true), _) => "connected".to_owned(),
                (_, Some(since)) => i64::try_from(since)
                    .ok()
                    .and_then(|since| jiff::Timestamp::from_second(since).ok())
                    .map_or_else(
                        || "offline".to_owned(),
                        |since| format!("offline since {since}"),
                    ),
                _ => "offline".to_owned(),
            };
            let name = row.computer.as_deref().unwrap_or_default();
            format!("{} ({state})", sheprd_automation::visible(name))
        }
        WebhookOwner::Unknown if row.claimed_by.is_empty() => "unknown computer".to_owned(),
        WebhookOwner::Unknown => format!(
            "unknown computer (claimed by {})",
            sheprd_automation::visible(&row.claimed_by.join(" and "))
        ),
        WebhookOwner::Other => "not Sheprd's".to_owned(),
    }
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
        Action::List { repo } => list(store, gh, repo, &address::known(), &until),
        Action::Add {
            script,
            trigger,
            repo,
            yes,
        } => {
            let path = known(script)?;
            let row = hook_row(store, &path, trigger, script)?;
            let (from_script, events) = trigger_github(store, &path, trigger, *yes)?;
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
            remove(store, gh, &slug, id, "this computer", *yes, &until)
        }
        Action::RemoveId { repo, id, yes } => {
            remove_id(store, gh, repo, *id, *yes, &address::known(), &until)
        }
    }
}

/// A repository's webhooks, each with the computer it sends to.
pub(crate) fn list<'a>(
    store: &Store,
    gh: Option<&Path>,
    repo: &str,
    known: &Known,
    until: &impl Fn() -> Until<'a>,
) -> Result<(String, Value)> {
    let ours = store.hooks()?;
    let listed = webhooks::list(gh, repo, until())?;
    crate::hooks::forget_deleted(store, repo, &ours, &listed)?;
    let mut unused = Vec::new();
    for mine in &ours {
        if crate::report::unused(store, mine)? {
            unused.push(mine);
        }
    }
    let rows = listed
        .into_iter()
        .map(|hook| {
            let mut row = classify(hook, repo, known, &ours);
            // Its script no longer has the trigger the record names.
            let reaches = |mine: &&HookRow| {
                row.url
                    .as_ref()
                    .is_some_and(|url| url.ends_with(&mine.token))
                    || mine
                        .github
                        .as_ref()
                        .is_some_and(|(slug, id)| *id == row.id && slug.eq_ignore_ascii_case(repo))
            };
            if row.owner == WebhookOwner::ThisComputer && unused.iter().any(reaches) {
                row.trigger = None;
            }
            row
        })
        .collect::<Vec<_>>();
    let mut text = format!("Webhooks of {repo}:");
    if rows.is_empty() {
        text.push_str(" none.");
    }
    for row in &rows {
        let _ = write!(
            text,
            "\n  {}  {}  {}",
            row.id,
            who(row),
            sheprd_automation::visible(row.url.as_deref().unwrap_or(&row.host)),
        );
        if !row.active {
            text.push_str("  turned off");
        }
        if let Some(said) = &row.last_response {
            let _ = write!(text, "  last: {}", sheprd_automation::visible(said));
        }
    }
    let silent = known.silent();
    if rows.iter().any(|row| row.owner == WebhookOwner::Unknown) {
        if known.computers.is_none() {
            text.push_str(
                "\nRemote control did not say which computers the fleet has, so an unknown one may be yours.",
            );
        } else if !silent.is_empty() {
            let _ = write!(
                text,
                "\nAn unknown one may be {}: not heard from yet, or on an older Sheprd.",
                sheprd_automation::visible(&silent.join(", "))
            );
        }
    }
    if known.base.is_none() {
        text.push_str(
            "\nThis computer's webhooks address is unknown: remote control is off or not ready.",
        );
    }
    let json = serde_json::to_value(RepoWebhooks {
        repo: repo.to_owned(),
        hooks: rows,
        fleet_known: known.computers.is_some(),
        not_heard_from: silent.into_iter().map(Into::into).collect(),
    })?;
    Ok((text, json))
}

/// Deletes webhook `id` of `repo` when it is a Sheprd computer's.
pub(crate) fn remove_id<'a>(
    store: &Store,
    gh: Option<&Path>,
    repo: &str,
    id: u64,
    yes: bool,
    known: &Known,
    until: &impl Fn() -> Until<'a>,
) -> Result<(String, Value)> {
    let hook = webhooks::list(gh, repo, until())?
        .into_iter()
        .find(|hook| hook.id == id)
        .ok_or_else(|| Error::Webhooks(format!("{repo} has no webhook {id}")))?;
    let row = classify(hook, repo, known, &store.hooks()?);
    if row.owner == WebhookOwner::Other {
        return Err(Error::Webhooks(format!(
            "webhook {id} of {repo} is not a Sheprd webhook; remove it on GitHub"
        )));
    }
    remove(store, gh, repo, id, &who(&row), yes, until)
}

/// Gives a trigger's webhook a new token, and with `secret` a new secret,
/// then moves its GitHub webhook to them. The old URL stops first, so a
/// leaked one is shut even when GitHub cannot be told; the store then says
/// GitHub is out of date until `add` or another `rotate` reaches it.
pub(crate) fn rotate(
    store: &Store,
    gh: Option<&Path>,
    row: &HookRow,
    secret: bool,
    base: std::result::Result<String, address::Unready>,
    script: &Path,
) -> Result<(String, Value)> {
    // Without an address there is no URL to give GitHub: change nothing.
    let base = match (base, &row.github) {
        (Ok(base), _) => Some(base),
        (Err(_), None) => None,
        (Err(why), Some(_)) => {
            return Err(Error::Webhooks(format!(
                "nothing rotated, as GitHub could not be given a new URL: {why}"
            )));
        }
    };
    let new = store.rotate_hook(&row.path, &row.name, secret)?;
    let path = format!("{PATH_PREFIX}{}", new.token);
    let url = base.as_ref().map(|base| format!("{base}{}", new.token));
    let what = if secret { "URL and secret" } else { "URL" };
    let mut text = format!(
        "{} has a new {what}; the old one no longer works.\n  url    {}",
        row.name,
        url.as_ref().unwrap_or(&path)
    );
    let mut updated = None;
    if let (Some((slug, id)), Some(url)) = (&new.github, &url) {
        let stop = AtomicBool::new(false);
        let until = Until {
            deadline: Instant::now() + GH_TIMEOUT,
            stop: &stop,
        };
        let body = webhooks::rotate_body(url, &new.secret);
        match webhooks::update(gh, slug, *id, &body, until) {
            Ok(()) => {
                store.set_hook_github(&row.path, &row.name, Some((slug, *id)))?;
                let _ = write!(text, "\nUpdated webhook {id} on {slug}.");
                updated = Some(true);
            }
            Err(error) if webhooks::is_gone(&error) => {
                store.set_hook_github(&row.path, &row.name, None)?;
                let _ = write!(
                    text,
                    "\nWebhook {id} is no longer on {slug}; `hooks github add` makes a new one."
                );
                updated = Some(false);
            }
            Err(error) => {
                return Err(Error::Webhooks(format!(
                    "{} has a new {what} and the old one no longer works, but webhook {id} on {slug} was not updated: {error}. Until it is, GitHub's deliveries are refused; run `hooks github add {} --trigger {} --yes` to update it",
                    row.name,
                    script.display(),
                    row.name
                )));
            }
        }
    } else {
        text.push_str("\nGive whoever sends to it the new one; `hooks show` prints it.");
    }
    let json = json!({
        "ok": true,
        "message": text,
        "path": path,
        "url": url,
        "secret_rotated": secret,
        "github_updated": updated,
    });
    Ok((text, json))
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

/// Makes GitHub hold the webhook the trigger needs: creates it, or brings
/// the one recorded, or one already pointing at the URL, in line.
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
    let recorded = store
        .hooks()?
        .into_iter()
        .find(|row| row.path == path && row.name == trigger)
        .and_then(|row| row.github);
    if let Some((repo, id)) = recorded
        .as_ref()
        .filter(|(repo, _)| !repo.eq_ignore_ascii_case(slug))
    {
        return Err(Error::Webhooks(format!(
            "{trigger} already has webhook {id} on {repo}; remove it with `hooks github remove` before adding one on {slug}"
        )));
    }
    let listed = webhooks::list(gh, slug, until())?;
    let found = recorded
        .and_then(|(_, id)| listed.iter().find(|hook| hook.id == id))
        .or_else(|| listed.iter().find(|hook| hook.url == url));
    let events_text = if events.is_empty() {
        "every event".to_owned()
    } else {
        events.join(", ")
    };
    let details = format!(
        "  url     {url}\n  events  {events_text}\n  content application/json, signed with {trigger}'s secret"
    );
    if let Some(found) = found {
        let id = found.id;
        let differs = found.differs(url, events);
        let why = if differs.is_empty() {
            "it matches the trigger, but GitHub does not say whether its secret does".to_owned()
        } else {
            differs.join(", ")
        };
        if !yes {
            let text = format!(
                "{slug} has webhook {id} for {trigger}: {why}.\nWould set it to:\n{details}\nNothing changed. Run again with --yes to set it."
            );
            return Ok((
                text.clone(),
                json!({ "ok": true, "created": false, "updated": false, "message": text,
                        "repo": slug, "id": id, "url": url, "events": events, "differs": differs }),
            ));
        }
        let body = webhooks::repair_body(url, secret, events);
        webhooks::update(gh, slug, id, &body, until())?;
        store.set_hook_github(path, trigger, Some((slug, id)))?;
        let text = format!(
            "Set webhook {id} on {slug} to {trigger}'s URL, secret and events ({events_text})."
        );
        return Ok((
            text.clone(),
            json!({ "ok": true, "created": false, "updated": true, "message": text,
                    "repo": slug, "id": id, "differs": differs }),
        ));
    }
    if !yes {
        let text = format!(
            "Would create a webhook on {slug}:\n{details}\nNothing created. Run again with --yes to create it."
        );
        return Ok((
            text.clone(),
            json!({ "ok": true, "created": false, "updated": false, "message": text,
                    "repo": slug, "url": url, "events": events }),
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
        json!({ "ok": true, "created": true, "updated": false, "message": text, "repo": slug, "id": id }),
    ))
}

/// Deletes webhook `id`, which sends to `who`.
fn remove<'a>(
    store: &Store,
    gh: Option<&Path>,
    slug: &str,
    id: u64,
    who: &str,
    yes: bool,
    until: &impl Fn() -> Until<'a>,
) -> Result<(String, Value)> {
    if !yes {
        let text = format!(
            "Would delete webhook {id} of {slug}, which sends to {who}; GitHub then stops sending to it.\nNothing deleted. Run again with --yes to delete it."
        );
        return Ok((
            text.clone(),
            json!({ "ok": true, "deleted": false, "message": text }),
        ));
    }
    match webhooks::delete(gh, slug, id, until()) {
        Ok(()) => {}
        // Gone already, say deleted on GitHub: only the record is left.
        Err(error) if webhooks::is_gone(&error) => {}
        Err(error) => return Err(error.into()),
    }
    for row in store.hooks()? {
        if row
            .github
            .as_ref()
            .is_some_and(|(repo, known)| repo.eq_ignore_ascii_case(slug) && *known == id)
        {
            store.set_hook_github(&row.path, &row.name, None)?;
        }
    }
    let text = format!("Deleted webhook {id} of {slug}, which sent to {who}.");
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
/// Only the version the person approved may change (`yes`) a repository: one
/// edited or pulled since may name another.
fn trigger_github(
    store: &Store,
    path: &str,
    trigger: &str,
    yes: bool,
) -> Result<(Option<String>, Vec<String>)> {
    let source = Source::read(Path::new(path))?;
    if yes && store.approved_hash(path)?.as_deref() != Some(source.hash.as_str()) {
        let name = store.script(path)?.map(|script| script.name);
        return Err(Error::NotApproved(name.unwrap_or_else(|| path.to_owned())));
    }
    let plan = Plan::build(&source, Limits::default())?;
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

fn classify(hook: webhooks::RepoHook, repo: &str, known: &Known, ours: &[HookRow]) -> RepoWebhook {
    let mut row = RepoWebhook {
        id: hook.id,
        host: host_of(&hook.url),
        events: hook.events,
        active: hook.active,
        last_response: hook.last_response,
        ..RepoWebhook::default()
    };
    match known.owner(&hook.url) {
        Owner::ThisComputer => {
            let token = hook.url.rsplit('/').next().unwrap_or_default();
            let current = ours.iter().find(|mine| mine.token == token);
            let found = current.or_else(|| {
                ours.iter().find(|mine| {
                    mine.github
                        .as_ref()
                        .is_some_and(|(slug, id)| *id == hook.id && slug.eq_ignore_ascii_case(repo))
                })
            });
            row.owner = WebhookOwner::ThisComputer;
            row.trigger = found.map(|mine| mine.name.clone());
            row.out_of_date = current.is_none();
            row.url = Some(hook.url);
        }
        Owner::Fleet(computer) => {
            row.owner = WebhookOwner::Fleet;
            row.computer = Some(computer.name.clone());
            row.connected = Some(computer.connected);
            row.offline_since = computer.offline_since_ms.map(|at| at / 1000);
        }
        Owner::Unknown(claims) => {
            row.owner = WebhookOwner::Unknown;
            row.claimed_by = claims.iter().map(|one| one.name.clone()).collect();
        }
        Owner::Other => {}
    }
    row
}

/// Only the host of a URL: its path, query or user part may hold a secret.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    authority.rsplit('@').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_webhooks_show_only_their_host() {
        for url in [
            "https://ci.example.com/hook?key=secret",
            "https://me:secret@ci.example.com/hook",
            "ci.example.com/x",
        ] {
            assert_eq!(host_of(url), "ci.example.com");
        }
    }
}
