//! The SSH commands the app ran on its hosts, by the feature that asked.
use serde::{Deserialize, Serialize};

/// How often SSH commands were asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallTally {
    /// In about the last minute.
    pub last_minute: u64,
    /// Since the app started.
    pub total: u64,
    /// Of `total`, those that got no connection.
    pub failed: u64,
    /// Of `total`, those left to an `ssh` of their own, so whether they
    /// connected is not known.
    pub unknown: u64,
}

/// One host's commands, over every address it was reached at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCalls {
    /// The host's label, or the SSH target when the window has no such host.
    pub host: String,
    /// The SSH targets counted.
    pub targets: Vec<String>,
    #[serde(flatten)]
    pub tally: CallTally,
    /// Busiest first.
    pub features: Vec<FeatureCalls>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureCalls {
    /// The part of the app that asked, by source file: `gpui/chat/link`.
    pub feature: String,
    #[serde(flatten)]
    pub tally: CallTally,
}
