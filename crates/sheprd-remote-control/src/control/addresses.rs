//! What kind of network each of this computer's addresses is on.

use serde::{Deserialize, Serialize};

/// Observed on the daemon's host, never inferred from the GUI host's adapters.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AddressDetails {
    pub interfaces: Vec<String>,
    pub kind: AddressKind,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressKind {
    // keep-sorted start
    Bridge,
    Local,
    Loopback,
    Tailscale,
    // keep-sorted end
    // Serde's forward-compatible fallback must be last.
    #[default]
    #[serde(other)]
    Other,
}

impl AddressKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bridge => "Network bridge",
            Self::Local => "Local network",
            Self::Loopback => "This computer only",
            Self::Other => "Network address",
            Self::Tailscale => "Tailscale",
        }
    }
}
