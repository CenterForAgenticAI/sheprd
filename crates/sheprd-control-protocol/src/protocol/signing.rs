//! The key agents sign commits with: its public half, and which computers
//! hold it, or the phones that sign instead. A person copies, replaces, and removes it in Settings.
use serde::{Deserialize, Serialize};
pub use sheprd_client::link::ops::{Approval, Protection};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SigningOp {
    Status,
    /// Makes the first key, never one in place of another, and opens the
    /// page it is on.
    Create,
    /// Opens Settings > Commit signing, where the key is.
    Open,
}

/// How a computer stands to the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    // keep-sorted start
    /// It holds the key, and signs.
    Holds,
    /// No longer in the fleet, though it was given the key.
    Left,
    /// It joined the fleet after the key was made: the person copies the
    /// key there, or it goes without.
    New,
    /// Its Sheprd is missing or too old.
    Old,
    /// It holds a later key, made on another computer.
    Other,
    /// It keeps no key, and asks the person's phone to sign.
    Phone,
    /// As [`Self::Phone`], but no phone that signs is paired with it, so
    /// commits there fail.
    Phoneless,
    /// The key was removed from it.
    Removed,
    /// Nothing there protects a key, so it was not given this one.
    Unprotected,
    Unreachable,
    /// Not asked yet.
    Waiting,
    // keep-sorted end
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub state: State,
    /// The private key is there, or may be: it was sent, and its removal
    /// was never confirmed.
    pub kept: bool,
    /// What protects it there.
    pub protection: Option<Protection>,
    /// The person chose to approve or sign each commit, and this computer,
    /// which may have the key, did not hear of it yet: it still signs
    /// without them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
}

/// A paired device with a signing key of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    /// `ecdsa-sha2-nistp256 AAAA…`, as GitHub takes it.
    pub public: String,
    pub fingerprint: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// The public key; `None` when there is none.
    pub public: Option<String>,
    pub computers: Vec<Computer>,
    /// How a commit gets its signature.
    #[serde(default)]
    pub approval: Approval,
    /// The public key's `SHA256:…`, as GitHub lists it.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// The phones and tablets that sign for this computer.
    #[serde(default)]
    pub devices: Vec<Device>,
}
