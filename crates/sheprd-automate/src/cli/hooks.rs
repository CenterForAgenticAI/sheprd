//! `hooks`: the URL token and secret of each `on_webhook` trigger. A hook's
//! full URL is remote control's webhooks address (`sheprd remote status`)
//! followed by its token; GitHub signs deliveries with its secret.

use super::{Arguments, Error as Usage};
use crate::{Error, Result, settings::Settings, store::Store};

pub(super) mod github;
use serde::Serialize;
use std::{fmt::Write as _, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    List,
    Show { script: PathBuf, trigger: String },
    Forget { script: PathBuf, trigger: String },
    Github(github::Action),
}

pub(super) fn parse(parsed: &mut Arguments) -> std::result::Result<Action, Usage> {
    let word = parsed
        .positional
        .first()
        .map(|word| word.to_string_lossy().into_owned());
    let target = |parsed: &mut Arguments| {
        let script = parsed.second("script")?.into();
        let trigger = parsed.trigger.take().ok_or(Usage::Missing("--trigger"))?;
        Ok::<_, Usage>((script, trigger))
    };
    Ok(match word.as_deref() {
        Some("list") | None => {
            parsed.extra(1)?;
            Action::List
        }
        Some("show") => {
            let (script, trigger) = target(parsed)?;
            Action::Show { script, trigger }
        }
        Some("forget") => {
            let (script, trigger) = target(parsed)?;
            Action::Forget { script, trigger }
        }
        Some("github") => Action::Github(github::parse(parsed)?),
        Some(other) => return Err(Usage::Unexpected(other.to_owned())),
    })
}

pub(super) fn writes(action: &Action) -> bool {
    match action {
        Action::List => false,
        Action::Github(github) => github::writes(github),
        Action::Show { .. } | Action::Forget { .. } => true,
    }
}

#[derive(Serialize)]
struct Listed {
    script: String,
    trigger: String,
    /// The URL's path; remote control's webhooks address goes before it.
    path: String,
    /// The full URL, when remote control's webhooks address is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The repository webhook `hooks github add` made: `owner/name`, id.
    #[serde(skip_serializing_if = "Option::is_none")]
    github: Option<(String, u64)>,
    created_at: i64,
}

#[derive(Serialize)]
struct Shown {
    #[serde(flatten)]
    hook: Listed,
    secret: String,
    /// The last deliveries, newest first.
    deliveries: Vec<crate::store::hooks::DeliveryRow>,
}

/// Deliveries `show` lists.
const SHOWN: i64 = 10;

/// The text and JSON a hooks command answers.
pub(super) fn answer(
    store: &Store,
    settings: &Settings,
    action: &Action,
    known: impl Fn(&std::path::Path) -> Result<String>,
) -> Result<(String, serde_json::Value)> {
    // Asked only where shown: a command that lists nothing need not wait on it.
    let base = match action {
        Action::List | Action::Show { .. } => crate::hooks::address::base().ok(),
        Action::Forget { .. } | Action::Github(_) => None,
    };
    let listed = |row: &crate::store::hooks::HookRow| Listed {
        script: row.path.clone(),
        trigger: row.name.clone(),
        path: format!("/h/{}", row.token),
        url: base.as_ref().map(|base| format!("{base}{}", row.token)),
        github: row.github.clone(),
        created_at: row.created_at,
    };
    let where_ = |hook: &Listed| {
        let mut text = hook.url.clone().unwrap_or_else(|| hook.path.clone());
        if let Some((repo, id)) = &hook.github {
            let _ = write!(text, "  (GitHub webhook {id} on {repo})");
        }
        text
    };
    let find = |script: &PathBuf, trigger: &str| -> Result<_> {
        let path = known(script)?;
        store
            .hooks()?
            .into_iter()
            .find(|row| row.path == path && row.name == trigger)
            .ok_or_else(|| Error::NoHook(format!("{} --trigger {trigger}", script.display())))
    };
    Ok(match action {
        Action::Github(github) => return github::answer(store, settings, github, known),
        Action::List => {
            let rows = store.hooks()?.iter().map(listed).collect::<Vec<_>>();
            let mut text = String::new();
            if rows.is_empty() {
                text.push_str(
                    "No webhooks yet. An approved script's sheprd.on_webhook trigger gets one.",
                );
            }
            for row in &rows {
                let _ = writeln!(text, "{} {}\n  {}", row.trigger, row.script, where_(row));
            }
            if !rows.is_empty() && base.is_none() {
                text.push_str(
                    "Put remote control's webhooks address (sheprd remote status) before a path.",
                );
            }
            let json = serde_json::to_value(&rows)?;
            (text, serde_json::json!({ "hooks": json }))
        }
        Action::Show { script, trigger } => {
            let row = find(script, trigger)?;
            let shown = Shown {
                hook: listed(&row),
                deliveries: store.deliveries(&row.path, &row.name, SHOWN)?,
                secret: row.secret,
            };
            let mut text = format!(
                "{} {}\n  url    {}\n  secret {}\nGive GitHub the full URL, content type application/json, and the secret, or run `hooks github add`.\n",
                shown.hook.trigger,
                shown.hook.script,
                where_(&shown.hook),
                shown.secret
            );
            if shown.deliveries.is_empty() {
                text.push_str("No deliveries yet.");
            } else {
                text.push_str("Last deliveries, newest first:");
            }
            for delivery in &shown.deliveries {
                let at = jiff::Timestamp::from_second(delivery.received_at)
                    .map(|at| at.to_string())
                    .unwrap_or_default();
                let _ = write!(
                    text,
                    "\n  {at}  {} {}  {}  {} bytes  {}",
                    delivery.status,
                    delivery.outcome,
                    sheprd_automation::visible(&delivery.event),
                    delivery.size,
                    sheprd_automation::visible(&delivery.delivery),
                );
            }
            (text, serde_json::to_value(&shown)?)
        }
        Action::Forget { script, trigger } => {
            let row = find(script, trigger)?;
            store.forget_hook(&row.path, &row.name)?;
            let text = format!(
                "Forgot the webhook of {trigger}; its URL no longer works. \
                 The daemon makes a new one within 30 seconds while the trigger exists."
            );
            let json = serde_json::json!({ "ok": true, "message": text });
            (text, json)
        }
    })
}
