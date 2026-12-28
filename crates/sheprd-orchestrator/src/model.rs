//! Records in the shapes the shared database stores them. JSON columns use
//! agent-launcher's serde field names, so either application decodes the
//! other's rows.

use super::{Error, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sheprd_client::protocol::AgentStatus;
use std::{collections::HashMap, path::PathBuf, str::FromStr};

/// Where an item comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Provider {
    Azure,
    Github,
    Gitlab,
    Beads,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Azure => "azure",
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Beads => "beads",
        }
    }
}

impl FromStr for Provider {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "azure" => Ok(Self::Azure),
            "github" => Ok(Self::Github),
            "gitlab" => Ok(Self::Gitlab),
            "beads" => Ok(Self::Beads),
            other => Err(Error::Provider(other.to_owned())),
        }
    }
}

/// Escapes one key component so joined keys stay injective.
fn component(value: &str) -> String {
    value.replace('%', "%25").replace(':', "%3A")
}

/// Whether `escaped` is what [`component`] makes of `value`, without building it.
fn escapes_to(value: &str, escaped: &str) -> bool {
    let mut rest = escaped.as_bytes();
    for byte in value.bytes() {
        let next = match byte {
            b'%' => rest.strip_prefix(b"%25"),
            b':' => rest.strip_prefix(b"%3A"),
            _ => rest.strip_prefix(&[byte]),
        };
        let Some(next) = next else {
            return false;
        };
        rest = next;
    }
    rest.is_empty()
}

/// Reverses [`component`]: `%3A` first, so an escaped `%253A` stays `%3A`.
fn uncomponent(value: &str) -> String {
    value.replace("%3A", ":").replace("%25", "%")
}

/// One synced source: a provider's view of one repository.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct SourceKey {
    pub provider: Provider,
    pub host: String,
    pub repository: String,
}

impl SourceKey {
    /// `provider:host:repository`, the `source` column of issues and
    /// checkpoints.
    pub fn canonical(&self) -> String {
        format!(
            "{}:{}:{}",
            self.provider.as_str(),
            component(&self.host),
            component(&self.repository)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ItemKey {
    pub source: SourceKey,
    /// An issue's number, `pr/<number>` for a GitHub pull request or GitLab
    /// merge request, or a Beads id.
    pub native_id: String,
}

impl ItemKey {
    pub fn canonical(&self) -> String {
        format!("{}:{}", self.source.canonical(), component(&self.native_id))
    }

    /// Whether [`Self::canonical`] is `key`. Lists are searched by key while
    /// rendering, so this allocates nothing, and tries the ID first: a
    /// repository's items share the rest.
    pub fn is_canonical(&self, key: &str) -> bool {
        let Some((source, native_id)) = key.rsplit_once(':') else {
            return false;
        };
        let mut parts = source.splitn(3, ':');
        escapes_to(&self.native_id, native_id)
            && parts.next() == Some(self.source.provider.as_str())
            && parts
                .next()
                .is_some_and(|host| escapes_to(&self.source.host, host))
            && parts
                .next()
                .is_some_and(|repository| escapes_to(&self.source.repository, repository))
    }
}

/// Parses [`ItemKey::canonical`]: escaped components never hold a `:`.
impl FromStr for ItemKey {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        let parts: Vec<&str> = value.split(':').collect();
        let [provider, host, repository, native_id] = parts[..] else {
            return Err(Error::ItemKey(value.to_owned()));
        };
        if native_id.is_empty() {
            return Err(Error::ItemKey(value.to_owned()));
        }
        Ok(Self {
            source: SourceKey {
                provider: provider.parse()?,
                host: uncomponent(host),
                repository: uncomponent(repository),
            },
            native_id: uncomponent(native_id),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub base_ref: String,
    pub head_ref: String,
    pub base_sha: String,
    pub head_sha: String,
    /// The repository holding the head branch, as `owner/name`.
    pub head_repository: Option<String>,
}

impl Item {
    /// What a run's page shows when its item is no longer listed, such as
    /// an issue closed since: the key alone, so the run keeps its controls.
    pub fn stand_in(key: ItemKey) -> Self {
        let number = key.native_id.strip_prefix("pr/").unwrap_or(&key.native_id);
        let identifier = match key.source.provider {
            Provider::Beads => key.native_id.clone(),
            // GitLab and Azure DevOps write a pull request `!id`; issues stay `#id`.
            Provider::Azure | Provider::Gitlab if key.native_id.starts_with("pr/") => {
                format!("!{number}")
            }
            _ => format!("#{number}"),
        };
        Self {
            key,
            identifier,
            title: "No longer listed".into(),
            description: None,
            state: "unlisted".into(),
            url: None,
            author: None,
            labels: Vec::new(),
            parent_id: None,
            blocked_by: Vec::new(),
            assignee: None,
            acceptance: None,
            priority: None,
            created_at: None,
            updated_at: None,
            pull_request: None,
            activity: None,
        }
    }
}

impl Item {
    /// The pull request, when it is GitHub's: the only kind whose status,
    /// conversation, and merge the app reads and acts on, and whose review
    /// prompt `gh` serves.
    pub fn github_pull_request(&self) -> Option<&PullRequest> {
        self.pull_request
            .as_ref()
            .filter(|_| self.key.source.provider == Provider::Github)
    }

    /// How urgent the item is, 0 the most: a bead's own priority, else the
    /// most urgent priority label it carries, such as `P0-critical`,
    /// `priority/p1`, or a team's own `hp:P0`.
    pub fn urgency(&self) -> Option<i64> {
        self.priority.or_else(|| {
            self.labels
                .iter()
                .filter_map(|label| label_priority(label))
                .min()
        })
    }

    /// Whether `login` is one of the people the item is assigned to,
    /// ignoring case as forges do.
    pub fn assigned_to(&self, login: &str) -> bool {
        self.assignee.as_deref().is_some_and(|assignees| {
            assignees
                .split(',')
                .any(|name| name.trim().eq_ignore_ascii_case(login))
        })
    }
}

/// What joins an item's assignees when a forge gives several: forge logins
/// hold neither a comma nor a space.
pub const ASSIGNEE_SEPARATOR: &str = ", ";

/// The priority a label names: `P` and a number as its last part, after any
/// `:` or `/` prefix, then nothing or a separator and words. `P2-medium` and
/// `hp:P0` name one; `P2P` and `Perf` do not.
pub fn label_priority(label: &str) -> Option<i64> {
    let last = label.rsplit([':', '/']).next()?.trim();
    let rest = last.strip_prefix(['P', 'p'])?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let after = rest[digits..].chars().next();
    if digits == 0 || digits > 2 || after.is_some_and(char::is_alphanumeric) {
        return None;
    }
    rest[..digits].parse().ok()
}

/// Provider-reported engagement counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub comments: Option<u64>,
    pub review_comments: Option<u64>,
    pub commits: Option<u64>,
}

/// An issue, pull request, or bead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub key: ItemKey,
    /// What the user reads: `#377`, or a Beads id.
    pub identifier: String,
    pub title: String,
    pub description: Option<String>,
    /// A bead's acceptance criteria; other providers have none.
    pub acceptance: Option<String>,
    /// The provider's own state word, such as `open`, `merged`, or `in_progress`.
    pub state: String,
    pub url: Option<String>,
    pub author: Option<String>,
    /// Who a bead is assigned to, which is who claimed it once it is in
    /// progress; for a GitHub or GitLab issue, its assignees' logins joined
    /// by [`ASSIGNEE_SEPARATOR`]. Other items leave it empty.
    pub assignee: Option<String>,
    pub labels: Vec<String>,
    pub parent_id: Option<String>,
    pub blocked_by: Vec<String>,
    pub priority: Option<i64>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub pull_request: Option<PullRequest>,
    pub activity: Option<Activity>,
}

/// A source's sync position. `pr_details` holds agent-launcher's opaque PR
/// revision markers; herdr-gpui keeps the ones it finds and adds none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub updated_at: Option<DateTime<Utc>>,
    pub etag: Option<String>,
    pub last_full_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub pr_details: HashMap<String, String>,
    #[serde(default)]
    pub pr_cursor: Option<u64>,
}

/// Which application dispatched a run, and so alone may write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    AgentLauncher,
    Sheprd,
    /// No application: a run found from its item's branch, never stored.
    Branch,
}

impl Owner {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentLauncher => "agent-launcher",
            // Persisted ownership must remain readable by earlier clients.
            Self::Sheprd => "herdr-gpui",
            Self::Branch => "branch",
        }
    }
}

impl FromStr for Owner {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "agent-launcher" => Ok(Self::AgentLauncher),
            "herdr-gpui" => Ok(Self::Sheprd),
            other => Err(Error::Owner(other.to_owned())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Provisioning,
    Starting,
    Running,
    NeedsInput,
    Idle,
    Completed,
    Failed,
    Cancelled,
    Disconnected,
}

/// The agent-launcher backend a run went through; herdr-gpui only uses Herdr.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Superset,
    Native,
    Herdr,
    Conductor,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub backend: Backend,
    pub id: String,
    pub host: Option<String>,
    pub path: Option<PathBuf>,
    pub branch: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    /// The canonical key of the item the run works on.
    pub item_key: String,
    pub workspace: Option<Workspace>,
    pub agent: String,
    pub model: Option<String>,
    pub state: RunState,
    pub message: Option<String>,
    pub session_id: Option<String>,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub owner: Owner,
}

impl Run {
    /// When the run began, unknown for one found from its branch.
    pub fn started(&self) -> Option<DateTime<Utc>> {
        (self.owner != Owner::Branch).then_some(self.started_at)
    }
}

/// Where a run's agent lives in Herdr, written by the run's owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HerdrSession {
    /// Receipt written only after this run creates its linked checkout.
    pub checkout_token: Option<String>,
    /// Explicit authority over a legacy terminal's displayed current process.
    pub adopted: Option<crate::actions::legacy::Receipt>,
    pub run_id: String,
    /// Legacy SSH destination, or an opaque comparison key for other routes.
    pub host: Option<String>,
    /// Exact execution route for new runs; absent only in legacy records.
    pub target: Option<sheprd_client::ConnectTarget>,
    /// The Herdr `--session` name, `None` for the default session.
    pub session: Option<String>,
    pub pane: Pane,
    pub agent_name: String,
    pub updated_at: DateTime<Utc>,
}

/// The terminal a run's agent is in, by the Herdr that runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pane {
    /// The checkout exists, but no agent terminal has started yet. Keeps the
    /// destination durable so failed launches can still be removed.
    Pending,
    /// Herdr 1's pane, in the workspace made for the run's worktree.
    Herdr1 {
        workspace_id: String,
        pane_id: String,
    },
    /// herdr-core's terminal, a shell in the run's worktree the agent was
    /// typed into. herdr-core keeps no workspaces: the app keeps the one
    /// that shows it.
    Herdr2 { terminal: String },
}

/// Which Herdr a dispatch starts its worktree and agent through, on the
/// repository's own host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Terminals {
    /// `herdr worktree create` and `herdr agent start`.
    #[default]
    Herdr1,
    /// Git for the worktree, in the folder Herdr 1 would use, and the agent
    /// typed into a herdr-core shell there (`sheprd_remote::work`).
    Herdr2,
}

/// An agent Herdr shows on one of the client's connected hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveAgent {
    pub terminals: Terminals,
    /// The endpoint it is on, by index in the window's list.
    pub endpoint: usize,
    /// `None` on this machine, else the SSH destination.
    pub host: Option<String>,
    pub session: Option<String>,
    pub workspace_id: String,
    pub pane_id: String,
    pub status: AgentStatus,
    /// The agent's own summary of what it is doing, if it gave one.
    pub title: Option<String>,
}
