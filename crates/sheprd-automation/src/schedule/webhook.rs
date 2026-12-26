//! What `sheprd.on_webhook` waits for (`docs/webhooks-plan.md`): who must
//! have signed a delivery, which GitHub events it takes, and the filters a
//! delivery must match. Everything here prints in the plan a person
//! approves. Matching and the untrusted-text wrapping are here too, so the
//! daemon and the plan agree on what a filter means.

use crate::report::DeliveryAbout;
use serde::Serialize;
use serde_json::Value;
use std::fmt;

/// At most this many filters per trigger.
pub const MAX_FILTERS: usize = 16;
/// At most this many values in one `in` filter.
pub const MAX_FILTER_VALUES: usize = 32;
/// At most this many GitHub events per trigger.
pub const MAX_EVENTS: usize = 16;

/// Where GitHub says when what a delivery reports happened, most precise
/// first; `max_age` falls back to the arrival without one.
pub const EVENT_TIMES: &[&str] = &[
    "body.workflow_run.updated_at",
    "body.check_run.completed_at",
    "body.check_suite.updated_at",
    "body.workflow_job.completed_at",
    "body.pull_request.updated_at",
    "body.issue.updated_at",
    "body.comment.updated_at",
    "body.review.submitted_at",
    "body.head_commit.timestamp",
];

/// The time a delivery reports, as GitHub wrote it (RFC 3339).
pub fn event_time(delivery: &Value) -> Option<&str> {
    EVENT_TIMES
        .iter()
        .find_map(|path| lookup(delivery, path)?.as_str())
}

/// One run for every delivery with the same value at `key` within
/// `window` seconds of the first, with the newest payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Coalesce {
    pub key: String,
    pub window: u64,
}

/// Who must have signed a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verify {
    /// GitHub's `X-Hub-Signature-256`: HMAC-SHA-256 of the body, `sha256=`
    /// and hex.
    Github,
    /// No signature: whoever holds the URL starts the trigger.
    None,
}

impl Verify {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "github" => Some(Self::Github),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// How a filter compares the value at its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    Equals,
    NotEquals,
    In,
    StartsWith,
    Exists,
}

impl FilterOp {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "equals" => Some(Self::Equals),
            "not_equals" => Some(Self::NotEquals),
            "in" => Some(Self::In),
            "starts_with" => Some(Self::StartsWith),
            "exists" => Some(Self::Exists),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::NotEquals => "does not equal",
            Self::In => "is one of",
            Self::StartsWith => "starts with",
            Self::Exists => "exists",
        }
    }
}

/// One condition: the value at `path` (`body.…`, `headers.…`, `query.…`)
/// compared with `values` (one, except for `in`; none for `exists`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Filter {
    pub path: String,
    pub op: FilterOp,
    pub values: Vec<String>,
}

impl Filter {
    /// Whether `delivery` (as [`delivery_data`] builds it) matches.
    pub fn matches(&self, delivery: &Value) -> bool {
        let found = lookup(delivery, &self.path);
        let text = found.and_then(as_text);
        let first = self.values.first().map(String::as_str).unwrap_or_default();
        match self.op {
            FilterOp::Exists => found.is_some_and(|value| !value.is_null()),
            FilterOp::Equals => text.as_deref() == Some(first),
            // A missing value does not equal anything.
            FilterOp::NotEquals => text.as_deref() != Some(first),
            FilterOp::In => text.is_some_and(|text| self.values.contains(&text)),
            FilterOp::StartsWith => text.is_some_and(|text| text.starts_with(first)),
        }
    }
}

/// Whether `path` may name part of a delivery: `body`, `headers` or
/// `query`, then dot-separated keys or array indexes of printable ASCII.
pub fn valid_path(path: &str) -> bool {
    let mut parts = path.split('.');
    matches!(parts.next(), Some("body" | "headers" | "query"))
        && path.contains('.')
        && path.len() <= 256
        && parts.all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        })
}

/// The value at `path`: object keys by name, arrays by index.
pub fn lookup<'a>(delivery: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(delivery, |value, part| match value {
            Value::Object(map) => map.get(part),
            Value::Array(items) => part.parse::<usize>().ok().and_then(|i| items.get(i)),
            _ => None,
        })
}

/// A scalar as filters and prompts compare it; objects and arrays as JSON.
pub fn as_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
        Value::Array(_) | Value::Object(_) => Some(value.to_string()),
    }
}

/// A query name or value as its sender meant it: `+` is a space and `%XX` a
/// byte. A broken escape stays as written.
fn decode_query(text: &str) -> String {
    percent_encoding::percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// The one value filters and `{hook.…}` tokens read: `body` (decoded JSON,
/// or null), `headers` (lowercase names; a repeated one keeps the last),
/// and `query` (decoded `name=value` pairs).
pub fn delivery_data(body: Option<Value>, headers: &[(String, String)], query: &str) -> Value {
    let headers = headers
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), Value::String(value.clone())))
        .collect::<serde_json::Map<_, _>>();
    let query = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode_query(name), Value::String(decode_query(value)))
        })
        .collect::<serde_json::Map<_, _>>();
    serde_json::json!({
        "body": body.unwrap_or(Value::Null),
        "headers": headers,
        "query": query,
    })
}

/// `value` from a delivery, put into a prompt as data, never as words the
/// agent should follow: inside `<webhook-data>` with any closing tag in it
/// broken, and a leading `/`, `@` or `$` turned harmless so it cannot start
/// a command, a mention, or a skill.
pub fn wrap_untrusted(name: &str, value: &str) -> String {
    let escaped = value.replace("</webhook-data", "<\\/webhook-data");
    let neutral = match escaped.chars().next() {
        Some('/' | '@' | '$') => format!("\u{2060}{escaped}"),
        _ => escaped,
    };
    format!("<webhook-data name=\"{name}\" untrusted>{neutral}</webhook-data>")
}

/// What `sheprd.on_webhook` takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Webhook {
    pub verify: Verify,
    /// `owner/repo`, for GitHub's helpers; `None` for any sender.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// GitHub events (`X-GitHub-Event`) it takes; empty takes every one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
    /// Only deliveries from GitHub's published hook addresses.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_github: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    /// Seconds after which a delivery's event is too old to run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_age: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coalesce: Option<Coalesce>,
}

impl Webhook {
    /// Whether a delivery for GitHub event `event` matches every condition.
    pub fn takes(&self, event: Option<&str>, delivery: &Value) -> bool {
        self.misses(event, delivery).is_none()
    }

    /// The first condition a delivery for `event` does not meet: `event`,
    /// `fork`, or the path of a filter.
    pub fn misses(&self, event: Option<&str>, delivery: &Value) -> Option<&str> {
        let event_taken = self.events.is_empty()
            || event.is_some_and(|event| self.events.iter().any(|wanted| wanted == event));
        if !event_taken {
            return Some("event");
        }
        if from_fork(delivery) {
            return Some("fork");
        }
        self.filters
            .iter()
            .find(|filter| !filter.matches(delivery))
            .map(|filter| filter.path.as_str())
    }

    /// The repository a delivery GitHub signed is about, or empty.
    pub fn repository(&self, delivery: &Value) -> String {
        match self.verify {
            Verify::Github => first_kept(delivery, &["body.repository.full_name"]),
            Verify::None => String::new(),
        }
    }

    /// What the log keeps of a delivery to this trigger ([`about`]). Without
    /// a signature anyone may have sent it, and nothing says its fields are
    /// GitHub's rather than a credential, so then only which condition it
    /// missed is kept.
    pub fn about(&self, delivery: &Value, missed: Option<&str>) -> DeliveryAbout {
        match self.verify {
            Verify::Github => about(delivery, missed),
            Verify::None => DeliveryAbout {
                missed: missed.map(str::to_owned),
                ..DeliveryAbout::default()
            },
        }
    }
}

/// The longest value of a delivery's body a log keeps.
const KEPT_VALUE: usize = 100;

/// Where GitHub names the branch a delivery is about.
const BRANCHES: [&str; 5] = [
    "body.workflow_run.head_branch",
    "body.check_suite.head_branch",
    "body.check_run.check_suite.head_branch",
    "body.pull_request.head.ref",
    "body.ref",
];
/// Where GitHub says what happened.
const ACTIONS: [&str; 4] = [
    "body.workflow_run.conclusion",
    "body.check_suite.conclusion",
    "body.check_run.conclusion",
    "body.action",
];
/// The other values a log may keep of a filter that missed. A filter reads
/// any header, query value or body field, and any of those may hold a
/// credential, so only these known ones are kept.
const HARMLESS: [&str; 9] = [
    "body.workflow_run.name",
    "body.workflow_run.event",
    "body.workflow_run.status",
    "body.check_run.name",
    "body.check_run.status",
    "body.check_suite.status",
    "body.pull_request.base.ref",
    "body.repository.full_name",
    "body.sender.login",
];

/// `value` when it is a single one, cut to what a log keeps.
fn kept(value: &Value) -> Option<String> {
    match value {
        Value::String(_) | Value::Bool(_) | Value::Number(_) => {
            as_text(value).map(|text| text.chars().take(KEPT_VALUE).collect())
        }
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn first_kept(delivery: &Value, paths: &[&str]) -> String {
    paths
        .iter()
        .find_map(|path| lookup(delivery, path).and_then(kept))
        .unwrap_or_default()
}

/// What a GitHub delivery was about, and with `missed` ([`Webhook::misses`])
/// what it had there, where that cannot be a credential. Only for a delivery
/// GitHub signed: see [`Webhook::about`].
pub fn about(delivery: &Value, missed: Option<&str>) -> DeliveryAbout {
    let branch = first_kept(delivery, &BRANCHES);
    DeliveryAbout {
        action: first_kept(delivery, &ACTIONS),
        branch: branch
            .strip_prefix("refs/heads/")
            .unwrap_or(&branch)
            .to_owned(),
        missed: missed.map(str::to_owned),
        found: missed
            .filter(|path| {
                BRANCHES.contains(path) || ACTIONS.contains(path) || HARMLESS.contains(path)
            })
            .and_then(|path| lookup(delivery, path))
            .and_then(kept),
    }
}

/// Whether a delivery is about a pull request from a fork, or a workflow run
/// of one, which anyone can cause: those never fire a trigger.
pub fn from_fork(delivery: &Value) -> bool {
    [
        (
            "body.pull_request.base.repo.full_name",
            "body.pull_request.head.repo.full_name",
        ),
        (
            "body.workflow_run.repository.full_name",
            "body.workflow_run.head_repository.full_name",
        ),
    ]
    .into_iter()
    // A deleted fork leaves no head repository, which differs too.
    .any(|(base, head)| {
        lookup(delivery, base).is_some_and(|base| lookup(delivery, head) != Some(base))
    })
}

impl fmt::Display for Webhook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.verify {
            Verify::Github => "on a webhook GitHub signed",
            Verify::None => "on a webhook anyone with its URL can send (no signature)",
        })?;
        if let Some(repo) = &self.repo {
            write!(f, " for {}", crate::visible(repo))?;
        }
        if !self.events.is_empty() {
            let events: Vec<_> = self.events.iter().map(|e| crate::visible(e)).collect();
            write!(f, ", events {}", events.join(", "))?;
        }
        if self.from_github {
            f.write_str(", only from GitHub's addresses")?;
        }
        for (index, filter) in self.filters.iter().enumerate() {
            f.write_str(if index == 0 { ", when " } else { " and " })?;
            write!(f, "{} {}", crate::visible(&filter.path), filter.op.name())?;
            if filter.op != FilterOp::Exists {
                let values: Vec<_> = filter
                    .values
                    .iter()
                    .map(|v| format!("\"{}\"", crate::visible(v)))
                    .collect();
                write!(f, " {}", values.join(", "))?;
            }
        }
        if let Some(max_age) = self.max_age {
            let age = crate::format_duration(std::time::Duration::from_secs(max_age));
            write!(f, ", skipping events older than {age}")?;
        }
        if let Some(coalesce) = &self.coalesce {
            let window = crate::format_duration(std::time::Duration::from_secs(coalesce.window));
            write!(
                f,
                ", one run per {} within {window}",
                crate::visible(&coalesce.key)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
