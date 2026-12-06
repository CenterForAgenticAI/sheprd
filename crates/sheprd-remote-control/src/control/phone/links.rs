//! How a phone reaches its paired computers, as it tells an agent
//! (`sheprd phone links`): each one's link, the address in use, how its
//! addresses' last tries went, and its recent link log. Only how the
//! phone connects, never what a computer shows. Only the asking
//! computer's own link names its addresses, device id, and log; another
//! computer's gives each try by its kind of address alone. The phone cuts
//! the list to fit the live socket's message limit.

use serde::{Deserialize, Serialize};

/// One paired computer's link, as the phone sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The name the phone shows for it.
    pub name: String,
    /// Its device id on the phone, which `links` and `retry` take too;
    /// empty for a computer other than the asking one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device: String,
    pub status: LinkStatus,
    /// Why it is offline, or the relay that banned the phone's address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The address its live socket is open at, or `relay`; `direct` for
    /// another computer's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// When it last sent its workspaces, in milliseconds since the Unix
    /// epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_ms: Option<u64>,
    /// Its addresses in the order the phone tries them, the relay last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Attempt>,
    /// The link's latest events, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<String>,
}

/// A link's state, as the phone's computer page words it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkStatus {
    Online,
    Connecting,
    Offline,
    RelayBanned,
    /// The computer no longer knows the phone.
    Revoked,
    /// The computer's Sheprd is too old for the app.
    Outdated,
    /// A state this Sheprd does not know, from a newer phone.
    #[serde(other)]
    Other,
}

impl LinkStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Connecting => "connecting",
            Self::Offline => "offline",
            Self::RelayBanned => "relay banned",
            Self::Revoked => "revoked",
            Self::Outdated => "outdated",
            Self::Other => "other",
        }
    }
}

/// How one address's latest try went.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    /// Its host, or `relay`; empty for another computer's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// What kind of address it is: Tailscale, Local network, and so on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// `None` before the phone tried it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<AttemptResult>,
    /// Why it failed, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptResult {
    Trying,
    Answered,
    Failed,
    #[serde(other)]
    Other,
}

impl AttemptResult {
    pub fn name(self) -> &'static str {
        match self {
            Self::Trying => "trying",
            Self::Answered => "answered",
            Self::Failed => "failed",
            Self::Other => "other",
        }
    }
}
