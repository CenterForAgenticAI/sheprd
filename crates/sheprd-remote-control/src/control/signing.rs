//! Signing Git commits and tags on a paired device
//! (`docs/remote-signing-plan.md`): what the `gpg.ssh.program` helper asks
//! the daemon, what a phone reads and answers, and reading the object being
//! signed ([`object`]). iOS checks its own copy against the same example
//! bodies (`Fixtures/signing/v1.json`).

pub mod object;
pub mod sshsig;

use serde::{Deserialize, Serialize};
use sheprd_client::link::ops::CommitKeyMode;
use std::time::Duration;

/// How long a commit waits for a person before it is made unsigned, or fails
/// where it is [`Submission::required`].
pub const PATIENCE: Duration = Duration::from_secs(10 * 60);
/// The largest commit or tag object a device is asked to sign.
pub const MAX_OBJECT: usize = 1024 * 1024;
/// The most bytes of Git objects sent with a request, so a device can list
/// the changed files itself.
pub const MAX_PROOF: usize = 2 * 1024 * 1024;
/// The largest `POST` or `PUT` body a phone sends here.
pub const MAX_BODY: usize = 4 * 1024;

/// One Git object, as `git cat-file` prints it, without its header.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GitObject {
    /// `commit` or `tree`.
    pub kind: String,
    /// Its content, base64.
    pub data: String,
}

/// What the helper asks to have signed. Only `object` is signed; the rest
/// is what this computer says, which no device can prove.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    /// The exact commit or tag, base64.
    pub object: String,
    /// The working folder.
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The chat it was asked from (`AGENT_CHAT_ENV`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Without a signature there is to be no commit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// A commit's first parent and the trees that differ from it, or the
    /// commit a tag names. Empty when they are more than [`MAX_PROOF`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proof: Vec<GitObject>,
}

/// What the helper sends over the control socket.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "ask")]
pub enum Ask {
    /// Asks every enrolled device. Answered with [`Answer::Pending`], or at
    /// once when nobody is there to ask.
    Submit(Box<Submission>),
    /// Waits up to [`super::ASK_WAIT`] for an answer. A request nobody waits
    /// for is withdrawn, so the helper asks again at once.
    Wait { id: String },
    /// The `git` that asked is gone.
    Withdraw { id: String },
    /// Which devices can sign.
    Status,
}

/// The daemon's answer to an [`Ask`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum Answer {
    Pending {
        id: String,
    },
    /// An armored SSH signature, checked against the device's key.
    Signed {
        signature: String,
    },
    Denied,
    /// Nobody answered in time.
    Expired,
    /// No device signs for this computer: sign as Git normally would.
    Off,
    /// Too many requests wait already.
    Busy,
    /// The object is not a commit or a tag.
    Refused,
    /// No such request: it was withdrawn, or the daemon restarted.
    Unknown,
    Status {
        devices: Vec<Signer>,
    },
}

/// A device that signs for this computer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Signer {
    pub name: String,
    /// `ecdsa-sha2-nistp256 AAAA…`, as GitHub takes it.
    pub key: String,
}

/// A request as a phone reads it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    /// The exact commit or tag, base64.
    pub object: String,
    pub computer: String,
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The chat's title and pane, when it was asked from one listed here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    /// How long it still waits: the two clocks may differ.
    pub remaining_ms: u64,
    /// What [`Submission::required`] said: silence stops the commit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// What [`Submission::proof`] held.
    pub proof: Vec<GitObject>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Requests {
    /// The signing key this computer has for the phone that asks, if any:
    /// its SEC1 point, base64url.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Oldest first.
    pub requests: Vec<Request>,
}

/// A phone's answer to a request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "decision")]
pub enum Decision {
    Deny,
    Sign {
        /// ECDSA over [`sshsig::signed_data`], raw `r || s`, base64url.
        signature: String,
    },
}

/// What came of a [`Decision`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Denied,
    /// Answered elsewhere, expired, or its `git` ended.
    Gone,
    Signed,
    /// The signature is not this device's over this object.
    Unverified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Decided {
    pub outcome: Outcome,
}

/// The key a phone enrolls: a P-256 point, SEC1 uncompressed, base64url.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Enrollment {
    pub key: String,
}

/// How this computer signs its agents' commits with the shared key
/// (`super::commit_key`), as a phone shows it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// The public key; `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<String>,
    /// This computer holds the private half too, and signs.
    pub holds: bool,
    pub mode: CommitKeyMode,
    /// The devices that sign for this computer with keys of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signers: Vec<Signer>,
}

/// The key a person has removed from every computer, by its public half.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Removal {
    pub key: String,
}

/// Whether the phone that asks can sign for this computer now.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Enrolled {
    pub enrolled: bool,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
