//! The operations hosts run, each defined once for this client and the
//! host's daemon. A host lists the names it knows with [`Capabilities`].

use super::{CallLimits, Operation};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A quick answer of a few kilobytes.
const QUICK: CallLimits = CallLimits {
    output: 256 * 1024,
    idle: Duration::from_secs(30),
};

/// The operations this host knows.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Known {
    pub operations: Vec<String>,
}

impl Operation for Capabilities {
    const NAME: &'static str = "capabilities";
    const LIMITS: CallLimits = QUICK;
    type Answer = Known;
}

/// How far back [`MetricsHistory`] reaches.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum MetricsRange {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
}

impl MetricsRange {
    pub const ALL: [Self; 6] = [
        Self::Hour,
        Self::SixHours,
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Quarter,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Hour => "1h",
            Self::SixHours => "6h",
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Quarter => "90d",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|range| range.name() == text)
    }

    pub fn minutes(self) -> u32 {
        const DAY: u32 = 24 * 60;
        match self {
            Self::Hour => 60,
            Self::SixHours => 6 * 60,
            Self::Day => DAY,
            Self::Week => 7 * DAY,
            Self::Month => 30 * DAY,
            Self::Quarter => 90 * DAY,
        }
    }

    /// Minutes in a step. Steps start at whole multiples of it since the
    /// Unix epoch, so every host's line up.
    pub fn step(self) -> u32 {
        match self {
            Self::Hour => 1,
            Self::SixHours => 5,
            Self::Day => 30,
            Self::Week => 4 * 60,
            Self::Month => 24 * 60,
            Self::Quarter => 2 * 24 * 60,
        }
    }

    pub fn steps(self) -> usize {
        (self.minutes() / self.step()) as usize
    }
}

/// What the host's remote control service recorded over `range`: its load
/// and its own agents.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MetricsHistory {
    pub range: MetricsRange,
}

/// One entry per step, oldest first, each the most seen at once in it; None
/// where the host was off or its service not running.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Metrics {
    /// Random, made once per host, so one reached two ways counts once.
    /// Empty when the service never recorded, and then so are its agents.
    pub machine: String,
    /// The last step, in steps since the Unix epoch.
    pub last_step: u32,
    /// Percent of all cores, and of memory.
    pub cpu: Vec<Option<u8>>,
    pub memory: Vec<Option<u8>>,
    pub working: Vec<Option<u16>>,
    /// Agents that waited for the person.
    pub waiting: Vec<Option<u16>>,
    /// Time agents spent in each during the step, summed over agents.
    pub working_seconds: Vec<Option<u32>>,
    pub waiting_seconds: Vec<Option<u32>>,
}

impl Operation for MetricsHistory {
    const NAME: &'static str = "metrics.history";
    const LIMITS: CallLimits = QUICK;
    type Answer = Metrics;
}

/// A checkout on the host, found by its repository's common Git folder and
/// its checked-out branch, as checkpoints name it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Checkout {
    pub repo_key: String,
    pub branch: String,
}

/// Snapshotting a large checkout hashes every changed file, which can be
/// quiet for a while, as `sheprd_vcs::checkpoint` allows.
const CHECKPOINT: CallLimits = CallLimits {
    output: 1024 * 1024,
    idle: Duration::from_secs(120),
};

/// One checkpoint, newest first in a listing.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    /// Unix seconds, on the host's clock.
    pub created: i64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
}

/// A checkout's checkpoints, newest first.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointList {
    pub checkout: Checkout,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointListing {
    pub checkpoints: Vec<Checkpoint>,
}

impl Operation for CheckpointList {
    const NAME: &'static str = "checkpoint.list";
    const LIMITS: CallLimits = CHECKPOINT;
    type Answer = CheckpointListing;
}

/// Takes a checkpoint now.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointTake {
    pub checkout: Checkout,
    pub label: String,
}

/// The checkpoint taken: `None` when nothing changed since the last.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointTaken {
    pub id: Option<String>,
}

impl Operation for CheckpointTake {
    const NAME: &'static str = "checkpoint.take";
    const LIMITS: CallLimits = CHECKPOINT;
    type Answer = CheckpointTaken;
}

/// Puts the checkout back to checkpoint `id`, after checkpointing the
/// current state.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointRestore {
    pub checkout: Checkout,
    pub id: String,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointRestored {}

impl Operation for CheckpointRestore {
    const NAME: &'static str = "checkpoint.restore";
    const LIMITS: CallLimits = CHECKPOINT;
    type Answer = CheckpointRestored;
}

/// What keeps a private key on a computer from being copied off it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    // keep-sorted start
    CredentialManager,
    Keychain,
    /// The Linux desktop's (Secret Service), encrypted with the login
    /// password. It opens only while the person's session has it unlocked.
    Keyring,
    Tpm,
    // keep-sorted end
}

/// A TPM may be slow, and is asked a few times.
const KEY: CallLimits = CallLimits {
    output: 16 * 1024,
    idle: Duration::from_secs(90),
};

/// Asks a computer about the key this person's agents sign commits with
/// (`crate::commit_key`), and whether it could protect one.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CommitKeyStatus {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommitKeyStanding {
    /// `None` when it was never offered one, or cannot open it any more.
    pub held: Option<CommitKeyHeld>,
    /// `None` when nothing there protects a key: never send it one.
    pub can: Option<Protection>,
    /// It asks before signing when told to ([`CommitKeyMode`]). One that
    /// predates that would sign without asking.
    #[serde(default)]
    pub confirms: bool,
}

impl Operation for CommitKeyStatus {
    const NAME: &'static str = "commit-key.status";
    const LIMITS: CallLimits = KEY;
    type Answer = CommitKeyStanding;
}

/// Offers a computer the key, its public half alone, or its removal.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CommitKeyOffer {
    /// When the key last changed, Unix milliseconds: the latest wins.
    pub updated_ms: u64,
    pub public: Option<String>,
    /// The private half, standard base64: only for a computer that
    /// answered it can protect it.
    pub seed: Option<String>,
    /// Only for a computer that answered `confirms`: others refuse it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CommitKeyMode>,
}

/// Wiped from memory once sent or taken.
impl Drop for CommitKeyOffer {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.seed);
    }
}

impl std::fmt::Debug for CommitKeyOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommitKeyOffer")
            .field("updated_ms", &self.updated_ms)
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

/// How a commit gets its signature. On the wire, whether it is confirmed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "bool", into = "bool")]
pub enum Approval {
    /// Signed at once.
    #[default]
    AtOnce,
    /// Waits for the person's word.
    Ask,
}

impl From<bool> for Approval {
    fn from(confirm: bool) -> Self {
        if confirm { Self::Ask } else { Self::AtOnce }
    }
}

impl From<Approval> for bool {
    fn from(approval: Approval) -> Self {
        approval == Approval::Ask
    }
}

/// The person's choice of [`Approval`]. It changes apart from the key, and
/// the latest change wins.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommitKeyMode {
    #[serde(rename = "confirm")]
    pub approval: Approval,
    /// When the person chose it, Unix milliseconds; 0 when they never did.
    pub updated_ms: u64,
}

impl CommitKeyMode {
    /// The later of two choices. Of two made at once, the one that asks.
    pub fn latest(self, other: Self) -> Self {
        std::cmp::max_by_key(other, self, |mode| (mode.updated_ms, mode.approval))
    }

    /// The same choice, made at `limit` at the latest: a clock ahead, or a
    /// made-up time, must not outlast later choices.
    #[must_use]
    pub fn made_by(self, limit: u64) -> Self {
        Self {
            updated_ms: self.updated_ms.min(limit),
            ..self
        }
    }
}

/// What a computer has of the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeldKey {
    /// None: it was never there, or was removed.
    Removed {
        /// The public half of the key the person asked there, from a phone,
        /// to have removed from every computer.
        everywhere: Option<String>,
    },
    /// The public half alone, so commits there go unsigned.
    Known { public: String },
    /// The private half too, so it signs.
    Holds {
        public: String,
        protection: Protection,
    },
}

impl HeldKey {
    pub const NONE: Self = Self::Removed { everywhere: None };

    pub fn public(&self) -> Option<&str> {
        match self {
            Self::Removed { .. } => None,
            Self::Known { public } | Self::Holds { public, .. } => Some(public),
        }
    }

    /// What protects the private half, where it is kept.
    pub fn protection(&self) -> Option<Protection> {
        match self {
            Self::Removed { .. } | Self::Known { .. } => None,
            Self::Holds { protection, .. } => Some(*protection),
        }
    }
}

/// The key a computer knows, and the choice made about using it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "HeldWire", into = "HeldWire")]
pub struct CommitKeyHeld {
    pub updated_ms: u64,
    pub key: HeldKey,
    pub mode: CommitKeyMode,
}

/// [`CommitKeyHeld`] as written, which every version since the first reads.
#[derive(Serialize, Deserialize)]
struct HeldWire {
    updated_ms: u64,
    public: Option<String>,
    protection: Option<Protection>,
    #[serde(default)]
    mode: CommitKeyMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remove_everywhere: Option<String>,
}

impl From<HeldWire> for CommitKeyHeld {
    fn from(wire: HeldWire) -> Self {
        let key = match (wire.public, wire.protection) {
            (None, _) => HeldKey::Removed {
                everywhere: wire.remove_everywhere,
            },
            (Some(public), None) => HeldKey::Known { public },
            (Some(public), Some(protection)) => HeldKey::Holds { public, protection },
        };
        Self {
            updated_ms: wire.updated_ms,
            key,
            mode: wire.mode,
        }
    }
}

impl From<CommitKeyHeld> for HeldWire {
    fn from(held: CommitKeyHeld) -> Self {
        let (public, protection, remove_everywhere) = match held.key {
            HeldKey::Removed { everywhere } => (None, None, everywhere),
            HeldKey::Known { public } => (Some(public), None, None),
            HeldKey::Holds { public, protection } => (Some(public), Some(protection), None),
        };
        Self {
            updated_ms: held.updated_ms,
            public,
            protection,
            mode: held.mode,
            remove_everywhere,
        }
    }
}

impl Operation for CommitKeyOffer {
    const NAME: &'static str = "commit-key.offer";
    const LIMITS: CallLimits = KEY;
    type Answer = CommitKeyHeld;
}
