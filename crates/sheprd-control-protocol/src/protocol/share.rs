//! Share-sheet catalog and dispatch: lists the hosts, projects, installed
//! ACP agents (with their models, thinking levels, and modes), and open
//! chats, and starts a new worktree + ACP chat (or messages an existing
//! chat) with shared screenshots and a prompt.

use serde::{Deserialize, Serialize};

/// The most attachments one share dispatch may carry.
pub const MAX_SHARE_ATTACHMENTS: usize = 4;
/// Maximum prompt size for a share dispatch, in UTF-8 bytes.
pub const MAX_SHARE_PROMPT: usize = 96 * 1024;
/// How long a share dispatch may wait while creating a worktree and starting
/// its ACP chat.
pub const DISPATCH_WAIT_SECONDS: u64 = 120;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShareOp {
    /// Returns the hosts, projects, agents/models, and existing chats the
    /// share sheet offers.
    Catalog,
    /// Creates a new worktree + ACP agent (or prompts an existing chat)
    /// with the shared prompt and screenshot files.
    Dispatch(Box<DispatchRequest>),
}

impl ShareOp {
    pub fn wait_seconds(&self) -> u64 {
        match self {
            Self::Catalog => 0,
            Self::Dispatch(_) => DISPATCH_WAIT_SECONDS,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatchRequest {
    pub target: DispatchTarget,
    #[serde(default)]
    pub prompt: String,
    /// Paths to staged screenshot/image files inside the app's share-uploads
    /// directory (or local absolute image paths from the CLI).
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Whether to bring Sheprd forward once dispatched.
    #[serde(default = "default_true")]
    pub focus: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewWorktreeTarget {
    /// Endpoint / host ID (e.g. `"local"` or an SSH/cloud endpoint ID).
    pub host_id: String,
    /// Absolute path to the repository or folder on `host_id`.
    pub project_path: String,
    /// Branch for the new worktree; empty generates a worktree slug.
    #[serde(default)]
    pub branch: String,
    /// Optional workspace label / title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// ACP provider name (`"claude"`, `"codex"`, `"gemini"`, ...).
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_option: Option<String>,
    #[serde(default)]
    pub auto_accept: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExistingWorktreeTarget {
    /// Endpoint / host ID (e.g. `"local"` or an SSH/cloud endpoint ID).
    pub host_id: String,
    /// Open workspace / worktree ID on `host_id`.
    pub workspace_id: String,
    /// ACP provider name (`"claude"`, `"codex"`, `"gemini"`, ...).
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_option: Option<String>,
    #[serde(default)]
    pub auto_accept: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DispatchTarget {
    NewWorktree(Box<NewWorktreeTarget>),
    ExistingWorktree(Box<ExistingWorktreeTarget>),
    ExistingChat { host_id: String, pane_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionChoice {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareAgent {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<OptionChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thought_levels: Vec<OptionChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_thought: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<OptionChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_option: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareProject {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub recent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareWorktree {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_state: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareHost {
    pub id: String,
    pub label: String,
    /// `"local"`, `"ssh"`, or `"cloud"`.
    pub kind: String,
    pub online: bool,
    #[serde(default)]
    pub projects: Vec<ShareProject>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktrees: Vec<ShareWorktree>,
    #[serde(default)]
    pub agents: Vec<ShareAgent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareChat {
    pub host_id: String,
    pub host_label: String,
    pub pane_id: String,
    pub workspace: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareCatalog {
    #[serde(default)]
    pub hosts: Vec<ShareHost>,
    #[serde(default)]
    pub chats: Vec<ShareChat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_host_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent: Option<String>,
    pub updated_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Catalog {
        catalog: ShareCatalog,
    },
    Dispatched {
        host_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane_id: Option<String>,
        message: String,
    },
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::protocol::{Call, Caller, Request, Response};

    #[test]
    fn share_requests_and_replies_round_trip() {
        let catalog = Request::Share(Call {
            caller: Caller::default(),
            op: ShareOp::Catalog,
        });
        let text = serde_json::to_string(&catalog).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), catalog);

        let dispatch = Request::Share(Call {
            caller: Caller::default(),
            op: ShareOp::Dispatch(Box::new(DispatchRequest {
                target: DispatchTarget::NewWorktree(Box::new(NewWorktreeTarget {
                    host_id: "local".into(),
                    project_path: "/Users/me/code/sheprd".into(),
                    branch: "fix/button-spacing".into(),
                    title: Some("Button spacing".into()),
                    agent: "claude".into(),
                    model: Some("claude-sonnet-4-5".into()),
                    model_option: Some("model".into()),
                    thought_level: Some("high".into()),
                    thought_option: Some("effort".into()),
                    mode: Some("default".into()),
                    mode_option: None,
                    auto_accept: false,
                })),
                prompt: "Fix the alignment shown in the screenshot".into(),
                attachments: vec!["/tmp/shot.png".into()],
                focus: true,
            })),
        });
        let text = serde_json::to_string(&dispatch).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["op"]["op"], "dispatch");
        assert_eq!(value["op"]["target"]["kind"], "new_worktree");
        assert_eq!(value["op"]["target"]["host_id"], "local");
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), dispatch);
        assert_eq!(dispatch.wait_seconds(), DISPATCH_WAIT_SECONDS);

        let reply = Response::Share {
            reply: Reply::Dispatched {
                host_id: "local".into(),
                workspace: Some("w1".into()),
                pane_id: Some("p1".into()),
                message: "Started Claude in fix/button-spacing".into(),
            },
        };
        let text = serde_json::to_string(&reply).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), reply);

        let existing = Request::Share(Call {
            caller: Caller::default(),
            op: ShareOp::Dispatch(Box::new(DispatchRequest {
                target: DispatchTarget::ExistingWorktree(Box::new(ExistingWorktreeTarget {
                    host_id: "local".into(),
                    workspace_id: "w42".into(),
                    agent: "codex".into(),
                    model: Some("gpt-5.4".into()),
                    model_option: Some("model".into()),
                    thought_level: Some("high".into()),
                    thought_option: Some("effort".into()),
                    mode: None,
                    mode_option: None,
                    auto_accept: true,
                })),
                prompt: "Check PR #2048".into(),
                attachments: vec![],
                focus: true,
            })),
        });
        let text = serde_json::to_string(&existing).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["op"]["target"]["kind"], "existing_worktree");
        assert_eq!(value["op"]["target"]["workspace_id"], "w42");
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), existing);
    }
}
