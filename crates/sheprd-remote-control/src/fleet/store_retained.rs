//! Persistence helpers for checkpoint-retained proofs (`Body::Remove`,
//! `Body::Admit`, `Body::Link`, and `Body::Rotate`) stored inside `peers.json`.

use super::{Inner, MAX_HELD_PER_PEER, RetainedRemoval};
use crate::control::fleet::{HostId, MemberId, Op, OpId, sync};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
pub(super) struct RetainedRemovalKept {
    pub(super) op: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) also: BTreeSet<String>,
}

/// Checkpoint-retained proof fields flattened into `Peers` in `peers.json`.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct RetainedKept {
    /// Unacknowledged `Body::Remove` operations retained across checkpoint
    /// pruning so offline peers still receive them via background flood.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) retained_removals: BTreeMap<String, RetainedRemovalKept>,
    /// Retained `Body::Admit` proofs for live members with `seq == 0` so
    /// delayed joins can still complete after checkpoints prune the original
    /// admission op.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) retained_admissions: BTreeMap<String, String>,
    /// Retained phone-signed `Body::Link` proofs (`"<phone_hex>:<host_hex>" ->
    /// base64url op`) so peers adopting a checkpoint can verify `state.links`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) retained_links: BTreeMap<String, String>,
    /// Retained member-signed `Body::Rotate` proofs (`"<member_hex>" ->
    /// base64url op`) so peers adopting a checkpoint can verify rotated
    /// member bundles.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) retained_rotations: BTreeMap<String, String>,
}

/// Decoded checkpoint-retained proof maps loaded from `peers.json`.
pub(super) struct DecodedRetained {
    pub(super) removals: BTreeMap<OpId, RetainedRemoval>,
    pub(super) admissions: BTreeMap<MemberId, Op>,
    pub(super) links: BTreeMap<(MemberId, HostId), Op>,
    pub(super) rotations: BTreeMap<MemberId, Op>,
}

pub(super) fn decode(kept: &RetainedKept) -> DecodedRetained {
    let removals = kept
        .retained_removals
        .iter()
        .take(MAX_HELD_PER_PEER)
        .filter_map(|(id, entry)| {
            let id = OpId::from_hex(id)?;
            let op = Op::decode(&sync::bytes(&entry.op).ok()?).ok()?;
            if op.id() != id {
                return None;
            }
            let also = entry
                .also
                .iter()
                .filter_map(|m| MemberId::from_hex(m))
                .collect();
            Some((id, RetainedRemoval { op, also }))
        })
        .collect();
    let admissions = kept
        .retained_admissions
        .iter()
        .take(sync::MAX_CHECKPOINT_ADMISSIONS)
        .filter_map(|(member, text)| {
            let member = MemberId::from_hex(member)?;
            let op = Op::decode(&sync::bytes(text).ok()?).ok()?;
            Some((member, op))
        })
        .collect();
    let links = kept
        .retained_links
        .iter()
        .take(sync::MAX_CHECKPOINT_LINKS)
        .filter_map(|(pair, text)| {
            let (phone, host) = pair.split_once(':')?;
            let phone = MemberId::from_hex(phone)?;
            let host = HostId::from_hex(host)?;
            let op = Op::decode(&sync::bytes(text).ok()?).ok()?;
            Some(((phone, host), op))
        })
        .collect();
    let rotations = kept
        .retained_rotations
        .iter()
        .take(sync::MAX_CHECKPOINT_ROTATIONS)
        .filter_map(|(member, text)| {
            let member = MemberId::from_hex(member)?;
            let op = Op::decode(&sync::bytes(text).ok()?).ok()?;
            Some((member, op))
        })
        .collect();
    DecodedRetained {
        removals,
        admissions,
        links,
        rotations,
    }
}

pub(super) fn encode(inner: &Inner) -> RetainedKept {
    RetainedKept {
        retained_removals: inner
            .retained_removals
            .iter()
            .map(|(id, kept)| {
                (
                    id.to_string(),
                    RetainedRemovalKept {
                        op: sync::text(&kept.op.encode()),
                        also: kept.also.iter().map(ToString::to_string).collect(),
                    },
                )
            })
            .collect(),
        retained_admissions: inner
            .retained_admissions
            .iter()
            .map(|(member, op)| (member.to_string(), sync::text(&op.encode())))
            .collect(),
        retained_links: inner
            .retained_links
            .iter()
            .map(|((phone, host), op)| (format!("{phone}:{host}"), sync::text(&op.encode())))
            .collect(),
        retained_rotations: inner
            .retained_rotations
            .iter()
            .map(|(member, op)| (member.to_string(), sync::text(&op.encode())))
            .collect(),
    }
}
