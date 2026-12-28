//! Agent authentication state carried over the attach protocol so phones and
//! remote desktops can sign into any ACP agent running on a headless host.

use serde::{Deserialize, Serialize};

/// Sign-in state for a chat whose agent requires authentication.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthPrompt {
    /// Agent identifier (e.g. `"claude"`, `"codex"`, `"gemini"`, `"copilot"`).
    pub agent: String,
    /// Human-readable display name (e.g. `"Claude"`, `"Codex"`).
    pub agent_name: String,
    /// Sign-in methods the client may start via [`crate::Command::StartAuth`].
    #[serde(default)]
    pub methods: Vec<AuthOption>,
    /// Current phase of the sign-in flow.
    pub state: AuthState,
}

/// One way the user can authenticate the agent.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthOption {
    /// Method identifier sent back in [`crate::Command::StartAuth`].
    pub id: String,
    /// Short button label (e.g. `"Sign in with Device Code"`, `"Use API Key"`).
    pub name: String,
    /// Optional one-line explanation shown under the button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Interaction shape for the UI.
    pub kind: AuthMethodKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethodKind {
    /// Opens an OAuth URL in the user's browser; may also accept a pasted code.
    ///
    /// Named explicitly because `snake_case` yields `o_auth`, which older daemons
    /// sent and which phones do not know; the alias still reads it.
    #[serde(rename = "oauth", alias = "o_auth")]
    OAuth,
    /// Device authorization flow: displays a short one-time code and URL.
    DeviceCode,
    /// Prompts the user for a provider API key.
    ApiKey,
    #[serde(other)]
    Other,
}

/// Current phase of an interactive agent sign-in.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "phase")]
pub enum AuthState {
    /// Agent rejected a session or turn with `auth_required`.
    Required { message: String },
    /// Sign-in has been started and awaits user action.
    InProgress {
        method_id: String,
        /// Verification or OAuth URL to open on the phone or desktop.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        /// Short one-time verification code (e.g. `ABCD-1234`) to enter on `url`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user_code: Option<String>,
        /// Concise status/instructions shown in the card.
        instructions: String,
        /// When true, show an input field to send back via [`crate::Command::SubmitAuthCode`].
        #[serde(default)]
        expects_code: bool,
        /// Label for the code/key input when `expects_code` is true.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code_label: Option<String>,
    },
    /// The sign-in attempt failed and can be retried.
    Failed { message: String },
}

#[cfg(test)]
mod tests {
    use super::AuthMethodKind;

    #[test]
    fn method_kinds_keep_the_names_phones_read() {
        for (kind, name) in [
            (AuthMethodKind::OAuth, "oauth"),
            (AuthMethodKind::DeviceCode, "device_code"),
            (AuthMethodKind::ApiKey, "api_key"),
            (AuthMethodKind::Other, "other"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<AuthMethodKind>(name.into()).unwrap(),
                kind
            );
        }
    }

    #[test]
    fn method_kinds_read_older_and_unknown_names() {
        for (name, kind) in [
            ("o_auth", AuthMethodKind::OAuth),
            ("passkey", AuthMethodKind::Other),
        ] {
            assert_eq!(
                serde_json::from_value::<AuthMethodKind>(name.into()).unwrap(),
                kind
            );
        }
    }
}
