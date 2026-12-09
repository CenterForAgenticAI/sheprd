//! Persistence helpers for checkpoint-retained proofs (`Body::Remove` and
//! `Body::Admit`) stored inside `peers.json`.

use super::{Inner, MAX_HELD_PER_PEER, RetainedRemoval};
use crate::control::fleet::{MemberId, Op, OpId, sync};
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
}

/// Decoded checkpoint-retained proof maps loaded from `peers.json`.
pub(super) struct DecodedRetained {
    pub(super) removals: BTreeMap<OpId, RetainedRemoval>,
    pub(super) admissions: BTreeMap<MemberId, Op>,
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
    DecodedRetained {
        removals,
        admissions,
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
    }
}
