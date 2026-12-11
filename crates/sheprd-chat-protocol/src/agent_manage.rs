//! Shared wire types for inspecting, installing, and authenticating ACP
//! coding agents on a host (local or remote).

use serde::{Deserialize, Serialize};

use crate::auth::{AuthOption, AuthPrompt};

/// Maximum byte length of a status or failure detail string sent to clients.
pub const MAX_AGENT_DETAIL_BYTES: usize = 512;

/// Maximum byte length of an authorization code or API key submitted by clients.
pub const MAX_AUTH_CODE_BYTES: usize = 512;

/// Stage of an agent installation job on a host.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentInstallStage {
    // keep-sorted start
    /// The last install attempt failed; `detail` explains why.
    Failed,
    /// Not currently installing.
    #[default]
    Idle,
    /// Download/install is in progress; `detail` describes the current step.
    Installing,
    // keep-sorted end
}

/// Current installation state for one agent.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentInstallStatus {
    pub stage: AgentInstallStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AgentInstallStatus {
    pub fn idle() -> Self {
        Self {
            stage: AgentInstallStage::Idle,
            detail: None,
        }
    }

    pub fn installing(detail: impl Into<String>) -> Self {
        Self {
            stage: AgentInstallStage::Installing,
            detail: Some(truncate_detail(detail.into())),
        }
    }

    pub fn failed(detail: impl Into<String>) -> Self {
        Self {
            stage: AgentInstallStage::Failed,
            detail: Some(truncate_detail(detail.into())),
        }
    }
}

/// Status and controls for one ACP coding agent on a host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ManagedAgent {
    /// Stable agent identifier (`Agent::name()`, e.g. `"claude"`).
    pub id: String,
    /// Human-readable display name (`Agent::display_name()`, e.g. `"Claude"`).
    pub name: String,
    /// Whether the agent binary or ACP adapter is currently installed on the host.
    pub installed: bool,
    /// Whether Sheprd can install this agent directly on this host.
    pub installable: bool,
    /// Whether credentials or a saved API key are detected on this host.
    pub authenticated: bool,
    /// Supported headless sign-in methods when the agent is installed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auth_methods: Vec<AuthOption>,
    /// Current install progress or last install failure.
    #[serde(default)]
    pub install: AgentInstallStatus,
    /// Active or failed host-level headless sign-in flow, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthPrompt>,
}

/// Full list of managed ACP agents reported by `GET /api/v2/agents`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ManagedAgentsStatus {
    pub agents: Vec<ManagedAgent>,
}

/// Request body for `POST /api/v2/agents/{agent}/auth/start`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StartAgentAuthRequest {
    pub method_id: String,
}

/// Request body for `POST /api/v2/agents/{agent}/auth/submit`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SubmitAgentAuthRequest {
    pub code: String,
}

/// Truncates a detail string safely on a UTF-8 char boundary to
/// [`MAX_AGENT_DETAIL_BYTES`].
pub fn truncate_detail(mut text: String) -> String {
    if text.len() <= MAX_AGENT_DETAIL_BYTES {
        return text;
    }
    let mut end = MAX_AGENT_DETAIL_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}
