//! Checkpoint wire payload and retained admission proof verification for
//! [`super::sync`].

use super::{Body, Error, Kind, Log, MemberId, Op, Result, sync};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

/// Maximum retained `Body::Admit` operations attached to a checkpoint snapshot
/// (at most one per live member).
pub const MAX_CHECKPOINT_ADMISSIONS: usize = super::MAX_COMPUTERS + super::MAX_PHONES;

/// Decoded pruned checkpoint snapshot and any retained admission proofs.
#[derive(Clone, Debug)]
pub struct DecodedCheckpoint {
    pub op: Op,
    pub state: Vec<u8>,
    pub admissions: Vec<Op>,
}

/// A pruned checkpoint operation and the canonical state bytes it commits to,
/// both base64url-encoded, carried when a caller's heads predate the sender's
/// pruned root.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub op: String,
    pub state: String,
    /// Retained signed `Body::Admit` operations for live members admitted
    /// before this checkpoint whose initial join handover may still be
    /// pending, so delayed joiners can still verify their own join signature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub admissions: Vec<String>,
}

impl Checkpoint {
    /// Encodes a checkpoint operation and its canonical state bytes.
    #[must_use]
    pub fn encode(root: &Op, state: &[u8]) -> Self {
        Self {
            op: URL_SAFE_NO_PAD.encode(root.encode()),
            state: URL_SAFE_NO_PAD.encode(state),
            admissions: Vec::new(),
        }
    }

    /// Attaches retained `Body::Admit` operations (base64url) to this snapshot.
    #[must_use]
    pub fn with_admissions(mut self, admissions: Vec<String>) -> Self {
        self.admissions = admissions;
        self
    }

    /// Decodes the checkpoint operation and canonical state bytes, enforcing
    /// [`super::MAX_OP`] and [`super::MAX_STATE`] before allocation.
    pub fn decode(&self) -> Result<(Op, Vec<u8>)> {
        if self.op.len() > super::MAX_OP / 3 * 4 + 4
            || self.state.len() > super::MAX_STATE / 3 * 4 + 4
        {
            return Err(Error::Bounds);
        }
        let op_bytes = URL_SAFE_NO_PAD
            .decode(&self.op)
            .map_err(|_| Error::Encoding)?;
        let op = Op::decode(&op_bytes)?;
        let state = URL_SAFE_NO_PAD
            .decode(&self.state)
            .map_err(|_| Error::Encoding)?;
        if state.len() > super::MAX_STATE {
            return Err(Error::Bounds);
        }
        Ok((op, state))
    }

    /// Decodes any retained admission operations attached to this snapshot,
    /// enforcing [`MAX_CHECKPOINT_ADMISSIONS`] and [`super::MAX_OP`].
    pub fn decode_admissions(&self) -> Result<Vec<Op>> {
        if self.admissions.len() > MAX_CHECKPOINT_ADMISSIONS {
            return Err(Error::Bounds);
        }
        for text in &self.admissions {
            if text.len() > super::MAX_OP / 3 * 4 + 4 {
                return Err(Error::Bounds);
            }
        }
        sync::decode_ops(&self.admissions)
    }
}

/// Whether `log` admits `member`, either via an in-log `Body::Admit` operation
/// ([`sync::admits`]) or via a retained `Body::Admit` proof carried beside a
/// pruned checkpoint snapshot (`admissions`).
///
/// The retained proof must still carry `member`'s own cryptographic
/// `joiner_signature` over `log.fleet()`, match the live member's key, kind,
/// and `admitted_by` recorded in `log.state()`, and verify under the
/// admitter's key whenever the admitter is still live in `log.state()`.
#[must_use]
pub fn admits_with_evidence(log: &Log, member: &MemberId, admissions: &[Op]) -> bool {
    if sync::admits(log, member) {
        return true;
    }
    let Some(live) = log.state().members.get(member) else {
        return false;
    };
    let fleet = log.fleet();
    admissions.iter().any(|op| {
        let Body::Admit(admit) = op.body() else {
            return false;
        };
        if op.unsigned().fleet != fleet
            || admit.bundle.id() != *member
            || live.admitted_by != Some(op.signer())
            || live.bundle.key != admit.bundle.key
            || live.bundle.kind != admit.bundle.kind
            || admit
                .bundle
                .verify_join(&fleet, &admit.joiner_signature)
                .is_err()
        {
            return false;
        }
        if let Some(admitter) = log.state().members.get(&op.signer()) {
            admitter.bundle.kind == Kind::Computer
                && admitter
                    .bundle
                    .verifying_key()
                    .and_then(|key| op.verify(&key))
                    .is_ok()
        } else {
            log.state().tombstones.contains(&op.signer())
        }
    })
}
