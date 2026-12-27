//! Webhooks as reports tell them: each one a host takes, what came to it,
//! and the delivery a run was started for. Never a URL, a token or a
//! secret, which `hooks show` prints when asked; what a delivery said is
//! untrusted text its reader must clean.

use serde::{Deserialize, Serialize};

/// The most deliveries of one webhook a [`super::Status`] lists.
pub const RECENT_DELIVERIES: usize = 20;

/// One webhook this host's daemon takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookStatus {
    /// The script whose trigger it starts; `None` for a repository's own,
    /// which only makes Sheprd read GitHub again sooner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// The trigger's name; empty for a repository's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub trigger: String,
    /// The GitHub repository (`owner/name`) it was registered on with
    /// `hooks github`; `None` when it was not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// GitHub still sends to the URL before the last `rotate`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub out_of_date: bool,
    /// The script has no such trigger any more, so what comes is refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unused: bool,
    /// When the last delivery it accepted came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_delivery: Option<i64>,
    /// What came, newest first, at most [`RECENT_DELIVERIES`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliveries: Vec<WebhookDelivery>,
}

/// One delivery and what became of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookDelivery {
    pub at: i64,
    /// `X-GitHub-Event`, or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub event: String,
    #[serde(flatten)]
    pub about: DeliveryAbout,
    /// What the sender was answered; 0 while GitHub is asked for it again.
    pub status: u16,
    /// `fired`, `filtered`, `unsigned`, ... (`hooks show`).
    pub outcome: String,
    /// The run it started, once there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<i64>,
    /// GitHub was asked for it again after an outage.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
}

/// What an accepted delivery was about, in a few short values: the only
/// parts of its body that are kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryAbout {
    /// What happened: a finished run's conclusion, else GitHub's `action`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    /// Why the trigger let it go: `event`, `fork`, or the path of the
    /// filter it did not match, such as `body.workflow_run.head_branch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed: Option<String>,
    /// What it had at that path, when that is a single value of a field
    /// known to hold no credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
}

/// The delivery a run was started for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunHook {
    /// `X-GitHub-Event`, or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub event: String,
    /// `X-GitHub-Delivery`, or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub delivery: String,
    /// The repository it was about (`owner/name`), or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repo: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
    /// The panes the run opened an agent in that still hold it, so a chat
    /// finds the delivery it exists for. Reported, never stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<String>,
}

/// Whose computer a repository's webhook sends to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookOwner {
    ThisComputer,
    /// Another computer of its fleet.
    Fleet,
    /// A Sheprd computer this fleet does not know.
    Unknown,
    /// Not Sheprd's, or an owner a newer version names.
    #[default]
    #[serde(other)]
    Other,
}

/// One webhook of a repository on GitHub, as `hooks github list` tells it:
/// never another computer's full URL, whose token may be all it takes to
/// start a script.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoWebhook {
    pub id: u64,
    pub owner: WebhookOwner,
    /// The fleet computer's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    /// Whether that computer is connected to the fleet now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected: Option<bool>,
    /// When it was seen to go, in seconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline_since: Option<u64>,
    /// Several fleet computers that say an unknown one is theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claimed_by: Vec<String>,
    /// The trigger it reaches, for this computer's; [`REPOSITORY_WEBHOOK`]
    /// for the repository's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// It sends to a URL this computer no longer answers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub out_of_date: bool,
    pub host: String,
    /// The full URL, for this computer's only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub events: Vec<String>,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_response: Option<String>,
}

/// What a repository's own webhook, which only sends nudges, is called where
/// a trigger's name goes.
pub const REPOSITORY_WEBHOOK: &str = "nudges";

/// `hooks github list --repo O/R --json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoWebhooks {
    /// `owner/name`.
    pub repo: String,
    pub hooks: Vec<RepoWebhook>,
    /// Whether remote control said which computers the fleet has.
    #[serde(default)]
    pub fleet_known: bool,
    /// Fleet computers an unknown webhook may belong to.
    #[serde(default)]
    pub not_heard_from: Vec<String>,
}

/// One repository's own webhook, as `hooks github status` tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoConnection {
    /// `owner/name`, lowercase.
    pub repo: String,
    /// `waiting` until the first signed delivery, then `connected`.
    pub state: String,
    /// GitHub's id for the webhook.
    pub id: u64,
    /// When the last signed delivery came, in Unix seconds, and its event.
    pub last_delivery_at: Option<i64>,
    pub last_event: Option<String>,
}

/// `hooks github status --json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoConnections {
    pub repositories: Vec<RepoConnection>,
    /// The GitHub repositories automations run on that have no webhook of
    /// their own here, `owner/name`, lowercase.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_connected: Vec<String>,
}

/// `hooks github add SCRIPT --trigger NAME --json` without `--yes`: what it
/// would make GitHub send, for the question a click answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct WebhookAdding {
    /// `owner/name`.
    pub repo: String,
    /// Every event when empty.
    #[serde(default)]
    pub events: Vec<String>,
}

/// `hooks show SCRIPT --trigger NAME --json`, as far as a button that copies
/// the URL or the secret reads it. Its `Debug` shows neither.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
pub struct WebhookSecrets {
    /// The full URL, when remote control's webhooks address is known.
    #[serde(default)]
    pub url: Option<String>,
    pub secret: String,
}

impl std::fmt::Debug for WebhookSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookSecrets").finish_non_exhaustive()
    }
}
