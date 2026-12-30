//! `hooks github connect|disconnect|status`: a repository's own webhook,
//! which no script needs. Its deliveries only tell Sheprd what to read from
//! GitHub again (`docs/webhooks-plan.md`, "Nudges"). As with a trigger's,
//! nothing is made or deleted on GitHub without `--yes`.

use super::{
    super::{Arguments, Error as Usage},
    github::{Adding, add},
};
use crate::{
    Error, Result,
    github::{parse_github_slug, webhooks},
    hooks::address::{self, Unready},
    settings::Settings,
    store::{Store, hooks::HookRow},
};
use serde_json::{Value, json};
use sheprd_automation::report::{RepoConnection, RepoConnections};
use sheprd_core_client::agent::Until;
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// How long one `gh` call may take.
const GH_TIMEOUT: Duration = Duration::from_secs(60);

/// The events whose deliveries become nudges (`hooks/nudges.rs`).
const EVENTS: [&str; 10] = [
    "check_run",
    "check_suite",
    "issue_comment",
    "pull_request",
    "pull_request_review",
    "pull_request_review_comment",
    "pull_request_review_thread",
    "push",
    "status",
    "workflow_run",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// `connect --repo O/R [--yes]`
    Connect { repo: String, yes: bool },
    /// `disconnect --repo O/R [--yes]`
    Disconnect { repo: String, yes: bool },
    /// `status [--repo O/R]`
    Status { repo: Option<String> },
}

/// The action, when the word after `github` is one of this file's.
pub(super) fn parse(parsed: &Arguments) -> Option<std::result::Result<Action, Usage>> {
    let word = parsed.positional.get(1)?.to_str()?;
    if !matches!(word, "connect" | "disconnect" | "status") {
        return None;
    }
    Some((|| {
        parsed.extra(2)?;
        if parsed.trigger.is_some() {
            return Err(Usage::Unexpected("--trigger".into()));
        }
        let repo = match parsed.repos.as_slice() {
            [] => None,
            [one] => Some(one.to_string_lossy().into_owned()),
            _ => return Err(Usage::Unexpected("--repo".into())),
        };
        let yes = parsed.yes;
        if word == "status" {
            return if yes {
                Err(Usage::Unexpected("--yes".into()))
            } else {
                Ok(Action::Status { repo })
            };
        }
        let repo = repo.ok_or(Usage::Missing("--repo"))?;
        Ok(if word == "connect" {
            Action::Connect { repo, yes }
        } else {
            Action::Disconnect { repo, yes }
        })
    })())
}

pub(super) fn writes(action: &Action) -> bool {
    !matches!(action, Action::Status { .. })
}

pub(super) fn answer(
    store: &Store,
    settings: &Settings,
    action: &Action,
) -> Result<(String, Value)> {
    let gh = settings.gh.as_deref();
    match action {
        Action::Connect { repo, yes } => connect(store, gh, repo, address::base(), *yes),
        Action::Disconnect { repo, yes } => disconnect(store, gh, repo, *yes),
        Action::Status { repo } => status(store, repo.as_deref()),
    }
}

/// `owner/name`, lowercase.
fn slug(repo: &str) -> Result<String> {
    parse_github_slug(&format!("https://github.com/{repo}"))
        .map(|(owner, name)| format!("{owner}/{name}").to_ascii_lowercase())
        .ok_or_else(|| Error::Webhooks(format!("{repo} is not a repository; use OWNER/NAME")))
}

pub(in crate::cli) fn connect(
    store: &Store,
    gh: Option<&Path>,
    repo: &str,
    base: std::result::Result<String, Unready>,
    yes: bool,
) -> Result<(String, Value)> {
    let slug = slug(repo)?;
    let base = base.map_err(|why| Error::Webhooks(why.to_string()))?;
    // Before GitHub has it, so the daemon knows the ping it sends at once.
    let row = store.repository_hook(&slug, crate::runner::now())?;
    let events = EVENTS.map(str::to_owned);
    let adding = Adding {
        path: &row.path,
        trigger: &row.name,
        secret: &row.secret,
        slug: &slug,
        events: &events,
        url: &format!("{base}{}", row.token),
        yes,
    };
    let stop = AtomicBool::new(false);
    let (mut text, json) = add(store, gh, &adding, &|| until(&stop))?;
    if yes {
        text.push_str("\n`hooks github status` says connected once GitHub's first delivery came.");
    }
    Ok((text, json))
}

fn until(stop: &AtomicBool) -> Until<'_> {
    Until {
        deadline: Instant::now() + GH_TIMEOUT,
        stop,
    }
}

pub(in crate::cli) fn disconnect(
    store: &Store,
    gh: Option<&Path>,
    repo: &str,
    yes: bool,
) -> Result<(String, Value)> {
    let slug = slug(repo)?;
    let row = rows(store)?
        .into_iter()
        .find(|row| row.repository() == Some(&slug))
        .ok_or_else(|| Error::Webhooks(format!("{slug} is not connected")))?;
    let answer = |text: String, deleted: bool| {
        let json = json!({ "ok": true, "deleted": deleted, "message": text, "repo": slug });
        Ok((text, json))
    };
    if !yes {
        return answer(
            format!(
                "Would delete {slug}'s webhook{}; Sheprd then reads {slug} only on its timers.\nNothing deleted. Run again with --yes to delete it.",
                row.github
                    .as_ref()
                    .map(|(_, id)| format!(" {id}"))
                    .unwrap_or_default()
            ),
            false,
        );
    }
    if let Some((repo, id)) = &row.github {
        let stop = AtomicBool::new(false);
        match webhooks::delete(gh, repo, *id, until(&stop)) {
            Err(error) if !webhooks::is_gone(&error) => return Err(error.into()),
            _ => {}
        }
    }
    store.forget_hook(&row.path, &row.name)?;
    answer(
        format!("Disconnected {slug}: its webhook is deleted and its URL no longer works."),
        true,
    )
}

fn rows(store: &Store) -> Result<Vec<HookRow>> {
    let mut rows = store.hooks()?;
    rows.retain(|row| row.repository().is_some());
    Ok(rows)
}

pub(in crate::cli) fn status(store: &Store, repo: Option<&str>) -> Result<(String, Value)> {
    let only = repo.map(slug).transpose()?;
    let mut found = Vec::new();
    for row in rows(store)? {
        let (Some(repo), Some((_, id))) = (row.repository(), &row.github) else {
            continue;
        };
        if only.as_deref().is_some_and(|only| only != repo) {
            continue;
        }
        let last = store.last_accepted(&row.path, &row.name)?;
        found.push(RepoConnection {
            repo: repo.to_owned(),
            state: if last.is_some() {
                "connected"
            } else {
                "waiting"
            }
            .to_owned(),
            id: *id,
            last_delivery_at: last.as_ref().map(|(at, _)| *at),
            last_event: last.map(|(_, event)| event),
        });
    }
    let mut text = String::new();
    for one in &found {
        let _ = write!(text, "{}  {}", one.repo, one.state);
        if let (Some(at), Some(event)) = (one.last_delivery_at, &one.last_event) {
            let at = jiff::Timestamp::from_second(at)
                .map(|at| at.to_string())
                .unwrap_or_default();
            let event = sheprd_automation::visible(event);
            let _ = write!(text, ", last delivery {at} ({event})");
        }
        text.push('\n');
    }
    if found.is_empty() {
        text.push_str(
            "Not connected: Sheprd reads GitHub on its timers. `hooks github connect --repo OWNER/NAME` makes it follow changes at once.",
        );
    }
    let not_connected = match &only {
        Some(_) => Vec::new(),
        None => not_connected(store, &found)?,
    };
    if !not_connected.is_empty() {
        let _ = write!(
            text,
            "\nNot connected yet: {}",
            sheprd_automation::visible(&not_connected.join(", "))
        );
    }
    let json = serde_json::to_value(RepoConnections {
        repositories: found,
        not_connected,
    })?;
    Ok((text.trim_end().to_owned(), json))
}

/// The GitHub repositories automations run on that `found` has none of.
fn not_connected(store: &Store, found: &[RepoConnection]) -> Result<Vec<String>> {
    let slugs = store
        .repos()?
        .iter()
        .filter_map(|repo| crate::github::repo_slug(Path::new(repo)).ok())
        .map(|(owner, name)| format!("{owner}/{name}").to_ascii_lowercase())
        .filter(|slug| found.iter().all(|one| one.repo != *slug))
        .collect::<BTreeSet<_>>();
    Ok(slugs.into_iter().collect())
}
