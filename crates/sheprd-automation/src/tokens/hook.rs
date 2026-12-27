//! `{hook.…}` tokens: what a webhook delivery carries, for the run it
//! started. Every value but the trigger's own name and the arrival time is
//! a stranger's text, so it reaches a step wrapped as data
//! ([`wrap_untrusted`]), and `sh` commands may not hold these tokens at all.

use crate::schedule::webhook::{as_text, lookup, valid_path, wrap_untrusted};
use serde_json::Value;

/// The `fire.hook` fields and their tokens. Deeper values are paths, as in
/// `{hook.body.workflow_run.head_sha}`.
pub const HOOK_FIELDS: &[(&str, &str)] = &[
    ("name", "{hook.name}"),
    ("event", "{hook.event}"),
    ("delivery", "{hook.delivery}"),
    ("received_at", "{hook.received_at}"),
    ("late", "{hook.late}"),
];

/// Where every hook token starts.
pub const HOOK_PREFIX: &str = "{hook.";

/// The delivery one run was started for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HookValues {
    /// The trigger's name, which the script chose.
    pub name: String,
    /// `X-GitHub-Event`, or empty.
    pub event: String,
    /// `X-GitHub-Delivery`, or empty.
    pub delivery: String,
    /// Unix seconds.
    pub received_at: u64,
    /// A delivery caught up after an outage.
    pub late: bool,
    /// [`crate::schedule::webhook::delivery_data`]: `body`, `headers`, `query`.
    pub data: Value,
}

impl HookValues {
    /// The value behind `token`; a path to nothing fills in empty, so a
    /// prompt never carries a token the agent could mistake for a command.
    pub fn get(&self, token: &str) -> Option<String> {
        let inner = token.strip_prefix(HOOK_PREFIX)?.strip_suffix('}')?;
        let trusted = match inner {
            "name" => Some(self.name.clone()),
            "received_at" => Some(self.received_at.to_string()),
            "late" => Some(self.late.to_string()),
            _ => None,
        };
        if trusted.is_some() {
            return trusted;
        }
        let text = match inner {
            "event" => self.event.clone(),
            "delivery" => self.delivery.clone(),
            path if valid_path(path) => lookup(&self.data, path)
                .and_then(as_text)
                .unwrap_or_default(),
            _ => return None,
        };
        Some(wrap_untrusted(inner, &text))
    }
}
