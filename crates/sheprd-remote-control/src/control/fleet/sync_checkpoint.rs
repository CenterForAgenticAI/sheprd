//! Checkpoint wire payload and retained admission/link/rotation proof
//! verification for [`super::sync`].

use super::{Body, Error, Kind, Log, MemberId, Op, Result, sync};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

/// Maximum retained `Body::Admit` operations attached to a checkpoint snapshot
/// (at most one per live member).
pub const MAX_CHECKPOINT_ADMISSIONS: usize = super::MAX_COMPUTERS + super::MAX_PHONES;
/// Maximum retained `Body::Link` operations attached to a checkpoint snapshot
/// (one per phone × live host, matching `state.rs::MAX_ALL_HOSTS * MAX_PHONES`).
pub const MAX_CHECKPOINT_LINKS: usize =
    (super::MAX_HOSTS + super::MAX_COMPUTERS) * super::MAX_PHONES;
/// Maximum raw byte length of a single `Body::Link` operation (max 773 bytes
/// with `MAX_PARENTS = 16` and 65-byte SEC1 key, plus headroom).
pub const MAX_LINK_OP_BYTES: usize = 1024;
/// Maximum retained `Body::Rotate` operations attached to a checkpoint snapshot
/// (at most one per live member).
pub const MAX_CHECKPOINT_ROTATIONS: usize = super::MAX_COMPUTERS + super::MAX_PHONES;
/// Maximum retained `Body::HostRemove` / `Body::Remove { also_hosts }`
/// operations attached to a checkpoint snapshot (at most one per live host).
pub const MAX_CHECKPOINT_HOST_REMOVALS: usize = super::MAX_HOSTS + super::MAX_COMPUTERS;
/// Base64url text length of a compressed 33-byte SEC1 P-256 verifying key.
const HOST_REMOVAL_KEY_TEXT_LEN: usize = 44;

/// Decoded pruned checkpoint snapshot and its retained cryptographic proofs.
#[derive(Clone, Debug)]
pub struct DecodedCheckpoint {
    pub op: Op,
    pub state: Vec<u8>,
    pub admissions: Vec<Op>,
    pub links: Vec<Op>,
    pub rotations: Vec<Op>,
    pub host_removals: Vec<Op>,
    pub host_removal_keys: Vec<[u8; 33]>,
}

impl DecodedCheckpoint {
    /// Borrows the retained root proofs as a [`super::CheckpointProofs`].
    #[must_use]
    pub fn proofs(&self) -> super::CheckpointProofs<'_> {
        super::CheckpointProofs {
            links: &self.links,
            rotations: &self.rotations,
            host_removals: &self.host_removals,
            host_removal_keys: &self.host_removal_keys,
        }
    }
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
    /// Retained phone-signed `Body::Link` operations backing active entries in
    /// `state.links`, so adopting peers verify every new/changed phone device
    /// key against the phone's own signature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// Retained member-signed `Body::Rotate` operations backing rotated
    /// bundles in `state.members`, so adopting peers verify every changed
    /// member bundle against the member's own signature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rotations: Vec<String>,
    /// Retained signed `Body::HostRemove` / `Body::Remove { also_hosts }`
    /// operations for hosts that were removed and re-added before this
    /// checkpoint, so adopting peers can distinguish legitimate re-additions
    /// from forged host changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_removals: Vec<String>,
    /// Base64url-encoded compressed 33-byte SEC1 verifying keys for tombstoned
    /// signers of [`Self::host_removals`], so host-removal proofs stay
    /// verifiable after their signer leaves the fleet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_removal_keys: Vec<String>,
}

impl Checkpoint {
    /// Encodes a checkpoint operation and its canonical state bytes.
    #[must_use]
    pub fn encode(root: &Op, state: &[u8]) -> Self {
        Self {
            op: URL_SAFE_NO_PAD.encode(root.encode()),
            state: URL_SAFE_NO_PAD.encode(state),
            admissions: Vec::new(),
            links: Vec::new(),
            rotations: Vec::new(),
            host_removals: Vec::new(),
            host_removal_keys: Vec::new(),
        }
    }

    /// Encodes `log`'s pruned checkpoint root, its committed state bytes, and
    /// its retained root `Body::Link`, `Body::Rotate`, and host-removal proofs,
    /// along with the total raw byte size of the encoded snapshot and proofs.
    pub fn encode_from_log(log: &Log) -> Result<Option<(Self, usize)>> {
        let Some((root, state)) = log.checkpoint_snapshot()? else {
            return Ok(None);
        };
        let root_bytes = root.encode();
        let mut raw_bytes = root_bytes.len().saturating_add(state.len());
        let mut links = Vec::new();
        for op in log.root_link_proofs().take(MAX_CHECKPOINT_LINKS) {
            let encoded = op.encode();
            raw_bytes = raw_bytes.saturating_add(encoded.len());
            links.push(URL_SAFE_NO_PAD.encode(encoded));
        }
        let mut rotations = Vec::new();
        for op in log.root_rotation_proofs().take(MAX_CHECKPOINT_ROTATIONS) {
            let encoded = op.encode();
            raw_bytes = raw_bytes.saturating_add(encoded.len());
            rotations.push(URL_SAFE_NO_PAD.encode(encoded));
        }
        let mut host_removals = Vec::new();
        for op in log
            .root_host_removal_proofs()
            .into_iter()
            .take(MAX_CHECKPOINT_HOST_REMOVALS)
        {
            let encoded = op.encode();
            raw_bytes = raw_bytes.saturating_add(encoded.len());
            host_removals.push(URL_SAFE_NO_PAD.encode(encoded));
        }
        let mut host_removal_keys = Vec::new();
        for key in log
            .root_host_removal_keys()
            .take(MAX_CHECKPOINT_HOST_REMOVALS)
        {
            raw_bytes = raw_bytes.saturating_add(key.len());
            host_removal_keys.push(URL_SAFE_NO_PAD.encode(key));
        }
        Ok(Some((
            Self {
                op: URL_SAFE_NO_PAD.encode(root_bytes),
                state: URL_SAFE_NO_PAD.encode(state),
                admissions: Vec::new(),
                links,
                rotations,
                host_removals,
                host_removal_keys,
            },
            raw_bytes,
        )))
    }

    /// Attaches retained `Body::Admit` proofs (base64url) to this snapshot
    /// without clearing any `links` or `rotations` proofs already attached.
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

    /// Decodes the checkpoint snapshot together with all retained proofs,
    /// enforcing every count and byte bound before allocation.
    pub fn decode_full(&self) -> Result<DecodedCheckpoint> {
        let (op, state) = self.decode()?;
        let admissions =
            decode_bounded(&self.admissions, MAX_CHECKPOINT_ADMISSIONS, super::MAX_OP)?;
        let links = decode_bounded(&self.links, MAX_CHECKPOINT_LINKS, MAX_LINK_OP_BYTES)?;
        let rotations = decode_bounded(&self.rotations, MAX_CHECKPOINT_ROTATIONS, super::MAX_OP)?;
        let host_removals = decode_bounded(
            &self.host_removals,
            MAX_CHECKPOINT_HOST_REMOVALS,
            super::MAX_OP,
        )?;
        let host_removal_keys = decode_bounded_keys(&self.host_removal_keys)?;
        Ok(DecodedCheckpoint {
            op,
            state,
            admissions,
            links,
            rotations,
            host_removals,
            host_removal_keys,
        })
    }
}

fn decode_bounded_keys(encoded: &[String]) -> Result<Vec<[u8; 33]>> {
    if encoded.len() > MAX_CHECKPOINT_HOST_REMOVALS {
        return Err(Error::Bounds);
    }
    let mut keys = Vec::with_capacity(encoded.len());
    for text in encoded {
        if text.len() != HOST_REMOVAL_KEY_TEXT_LEN {
            return Err(Error::Bounds);
        }
        let raw = URL_SAFE_NO_PAD.decode(text).map_err(|_| Error::Encoding)?;
        let key: [u8; 33] = raw.try_into().map_err(|_| Error::Encoding)?;
        keys.push(key);
    }
    Ok(keys)
}

fn decode_bounded(encoded: &[String], max_count: usize, max_op_bytes: usize) -> Result<Vec<Op>> {
    if encoded.len() > max_count {
        return Err(Error::Bounds);
    }
    let max_text = max_op_bytes / 3 * 4 + 4;
    for text in encoded {
        if text.len() > max_text {
            return Err(Error::Bounds);
        }
    }
    sync::decode_ops(encoded)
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
