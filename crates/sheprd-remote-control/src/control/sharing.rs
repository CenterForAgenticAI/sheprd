//! Control-socket types for read-only shared sessions, shared between
//! `sheprd-gpui` and `sheprd-remote-control` without pulling Tokio into the GUI.

use super::{ErrorCode, RelayState, Status};
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::EndpointId;
use std::{collections::BTreeMap, fmt};
use uuid::Uuid;

/// Whether a share streams live while the host stays online, or uploads a
/// frozen end-to-end encrypted snapshot that stays on the relay until expiry.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareMode {
    #[default]
    Live,
    Static,
}

/// How much prior history a share includes. Defaults to `FromNow` so existing
/// conversation turns stay excluded unless the owner explicitly selects `All`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareHistory {
    All,
    #[default]
    FromNow,
}

/// The image a share link shows where it is posted, such as on X, Discord, or
/// Messages. Anyone with the link can see it, and those sites keep a copy, so
/// a share shows none unless its owner picks one when sharing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareCard {
    #[default]
    None,
    /// The first shared prompt, and how much the session has done.
    Activity,
    /// The newest shared messages.
    Transcript,
}

/// A rendered link-preview card, for the owner to see before sharing.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct CardImage {
    /// The PNG, in standard base64.
    pub png: String,
    pub width: u32,
    pub height: u32,
    /// Names this exact image for the create request, so the link publishes
    /// what the owner saw rather than one redrawn later. An older host
    /// sends none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
}

impl fmt::Debug for CardImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "CardImage({}x{}, {} bytes)",
            self.width,
            self.height,
            self.png.len()
        )
    }
}

/// A one-time HTTPS fragment invitation link returned to the owner. Redacted in
/// `Debug` so logs never record bearer credentials.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ShareLink(String);

impl ShareLink {
    pub fn new(link: String) -> Self {
        Self(link)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ShareLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted share link]")
    }
}

/// Speaker/kind of one row in the owner's guest preview.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewRole {
    Agent,
    Tool,
    User,
}

/// One filtered entry from the host's allowlist projection, for Preview as guest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreviewEntry {
    pub role: PreviewRole,
    pub text: String,
}

/// Exact guest-visible projection of a chat under a chosen policy, before any
/// share or grant is created.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SharePreview {
    pub entries: Vec<PreviewEntry>,
    pub truncated: bool,
    pub total_entries: usize,
    /// The card the link would show, when one was asked for and the host
    /// could draw it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<CardImage>,
}

/// Non-secret summary of one active host share. Never carries capabilities.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ShareSummary {
    pub share: Uuid,
    pub pane: String,
    /// Whether this share streams live or is a static snapshot on the relay.
    #[serde(default)]
    pub mode: ShareMode,
    pub history: ShareHistory,
    pub include_tools: bool,
    pub created_ms: u64,
    pub expires_ms: u64,
    pub grants: usize,
    pub relay: String,
    /// The card its link shows; `None` also when the relay cannot hold one.
    #[serde(default)]
    pub card: ShareCard,
    /// Guests reading it now; an older daemon says 0.
    #[serde(default)]
    pub viewers: usize,
}

/// Returned once when the owner confirms creating a share and its first link.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ShareCreated {
    pub share: ShareSummary,
    pub grant: Uuid,
    pub link: ShareLink,
}

/// How the local daemon reaches a remote machine when hosting a fallback share
/// for a chat running on another connected host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "transport")]
pub enum ShareTransport {
    Ssh { target: String },
    Wsl { distro: String },
}

/// How to attach read-only to a remote chat on the host named by
/// [`ShareTransport`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ShareAttach {
    Connect {
        endpoint: EndpointId,
    },
    Observe {
        agent: String,
        session_id: String,
        pid: u32,
        started_ticks: u64,
        pane: String,
    },
}

/// Explicit remote chat target for a fallback share hosted by this machine's
/// daemon when the remote host's own daemon cannot host the share.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ShareSource {
    pub transport: ShareTransport,
    pub attach: ShareAttach,
}

/// A structured error returned over `sheprd-remote-control share` on a remote host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HostError {
    pub code: ErrorCode,
    pub message: String,
}

/// Request sent over stdin to `sheprd-remote-control share` on a remote host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action")]
pub enum HostRequest {
    /// Checks whether this host's daemon can share `pane`: returns configured
    /// HTTPS relays, active shares for `pane`, and an initial guest preview.
    Probe {
        pane: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint: Option<EndpointId>,
        #[serde(default)]
        history: ShareHistory,
        #[serde(default)]
        include_tools: bool,
    },
    /// Lists all active shares on this host.
    List,
    /// Computes the guest preview for `pane` under the chosen policy, with
    /// the card its link would show. An older host ignores `card` and `mode`.
    Preview {
        pane: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint: Option<EndpointId>,
        #[serde(default)]
        mode: ShareMode,
        #[serde(default)]
        history: ShareHistory,
        #[serde(default)]
        include_tools: bool,
        #[serde(default)]
        card: ShareCard,
        /// How long the link would last, for the card's expiry.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lifetime_secs: Option<u64>,
    },
    /// Creates an expiring share and invitation link on this host.
    Create {
        pane: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint: Option<EndpointId>,
        #[serde(default)]
        mode: ShareMode,
        #[serde(default)]
        history: ShareHistory,
        #[serde(default)]
        include_tools: bool,
        #[serde(default)]
        card: ShareCard,
        /// The previewed card to publish ([`CardImage::token`]); without it
        /// the link has no card.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_token: Option<String>,
        lifetime_secs: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay: Option<String>,
    },
    /// Revokes one grant on `share`, or stops the whole share when `grant` is
    /// omitted.
    Revoke {
        share: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grant: Option<Uuid>,
    },
}

/// Response printed as one JSON line by `sheprd-remote-control share`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum HostResponse {
    Probe {
        relays: Vec<String>,
        /// Static snapshot maximum lifetime (seconds) advertised by each known
        /// HTTPS relay; relays absent or 0 do not advertise static support yet.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        relay_static_max: BTreeMap<String, u32>,
        active: Vec<ShareSummary>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<SharePreview>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_error: Option<HostError>,
    },
    List {
        shares: Vec<ShareSummary>,
    },
    Preview(SharePreview),
    Created(ShareCreated),
    Done,
    Error(HostError),
}

/// Configured HTTPS relays in `status`, listening ones first.
#[must_use]
pub fn listening_relays(status: &Status) -> Vec<String> {
    let mut listening = Vec::new();
    let mut configured = Vec::new();
    for (endpoint, relay) in &status.relays {
        if !endpoint.starts_with("https://") {
            continue;
        }
        if matches!(relay.state, RelayState::Listening { .. }) {
            listening.push(endpoint.clone());
        } else {
            configured.push(endpoint.clone());
        }
    }
    listening.extend(configured);
    listening
}

/// Known static snapshot maximum lifetimes (seconds) by HTTPS relay endpoint.
#[must_use]
pub fn relay_static_max(status: &Status) -> BTreeMap<String, u32> {
    status
        .relays
        .iter()
        .filter(|(endpoint, _)| endpoint.starts_with("https://"))
        .filter_map(|(endpoint, relay)| Some((endpoint.clone(), relay.static_share_max_secs?)))
        .collect()
}
