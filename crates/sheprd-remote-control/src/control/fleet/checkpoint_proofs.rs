//! Root-state proof collection and verification helpers for pruned fleet
//! checkpoints (`Body::Link`, `Body::Rotate`, and host-removal proofs).

use super::{
    Body, FleetId, HostId, Kind, MemberId, Op, State, sha256,
    sync::{MAX_CHECKPOINT_HOST_REMOVALS, MAX_CHECKPOINT_LINKS, MAX_CHECKPOINT_ROTATIONS},
};
use p256::ecdsa::VerifyingKey;
use std::collections::BTreeMap;

/// Borrowed slices of verified root proofs accompanying a checkpoint snapshot.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckpointProofs<'a> {
    pub links: &'a [Op],
    pub rotations: &'a [Op],
    pub host_removals: &'a [Op],
    pub host_removal_keys: &'a [[u8; 33]],
}

pub(super) type RootProofs = (
    BTreeMap<(MemberId, HostId), Op>,
    BTreeMap<MemberId, Op>,
    BTreeMap<HostId, Op>,
    BTreeMap<MemberId, [u8; 33]>,
);

pub(super) fn removes_host_op(op: &Op, host_id: &HostId) -> bool {
    match op.body() {
        Body::HostRemove(removed) => removed == host_id,
        Body::Remove(remove) => remove.also_hosts.contains(host_id),
        _ => false,
    }
}

/// Builds a lookup table of compressed 33-byte SEC1 member verifying keys from
/// known states, operations, previously retained tombstone keys, and incoming
/// checkpoint proof keys so host-removal proofs remain verifiable even after
/// their signer is removed (`tombstones`).
pub(super) fn collect_known_signer_keys<'a>(
    states: &[&State],
    ops: impl Iterator<Item = &'a Op>,
    retained: &BTreeMap<MemberId, [u8; 33]>,
    incoming: &[[u8; 33]],
) -> BTreeMap<MemberId, [u8; 33]> {
    let mut keys = retained.clone();
    for state in states {
        for (id, member) in &state.members {
            keys.entry(*id).or_insert(member.bundle.key);
        }
    }
    for op in ops {
        let bundle = match op.body() {
            Body::Found(bundle) | Body::Rotate(bundle) => bundle,
            Body::Admit(admit) => &admit.bundle,
            _ => continue,
        };
        keys.entry(bundle.id()).or_insert(bundle.key);
    }
    for raw in incoming {
        if VerifyingKey::from_sec1_bytes(raw).is_ok() {
            let id = MemberId(sha256(&[raw]));
            keys.entry(id).or_insert(*raw);
        }
    }
    keys
}

/// Collects verified `Body::Link`, `Body::Rotate`, and host-removal proofs
/// (plus verifying keys for tombstoned host-removal signers) from `sources`
/// matching `root_state`'s exact `links`, rotated `members`, and live `hosts`.
pub(super) fn collect_root_proofs<'a>(
    fleet: FleetId,
    root_state: &State,
    sources: impl Iterator<Item = &'a Op>,
    extra_keys: &BTreeMap<MemberId, [u8; 33]>,
) -> RootProofs {
    let mut links: BTreeMap<(MemberId, HostId), Op> = BTreeMap::new();
    let mut rotations: BTreeMap<MemberId, Op> = BTreeMap::new();
    let mut host_removals: BTreeMap<HostId, Op> = BTreeMap::new();
    let mut host_removal_keys: BTreeMap<MemberId, [u8; 33]> = BTreeMap::new();
    for op in sources {
        if op.unsigned().fleet != fleet {
            continue;
        }
        match op.body() {
            Body::Link(link) => {
                let key = (op.signer(), link.host);
                if root_state.links.get(&key) != Some(&link.device_key) {
                    continue;
                }
                let Some(phone) = root_state
                    .members
                    .get(&op.signer())
                    .filter(|m| m.bundle.kind == Kind::Phone && op.unsigned().seq <= m.seq)
                else {
                    continue;
                };
                if phone
                    .bundle
                    .verifying_key()
                    .and_then(|vk| op.verify(&vk))
                    .is_err()
                {
                    continue;
                }
                let replace = links
                    .get(&key)
                    .is_none_or(|prev| op.unsigned().seq >= prev.unsigned().seq);
                if replace && (links.contains_key(&key) || links.len() < MAX_CHECKPOINT_LINKS) {
                    links.insert(key, op.clone());
                }
            }
            Body::Rotate(bundle) => {
                let id = op.signer();
                let Some(member) = root_state.members.get(&id).filter(|m| {
                    m.rotated > 0 && m.rotated == op.unsigned().seq && m.bundle == *bundle
                }) else {
                    continue;
                };
                if member
                    .bundle
                    .verifying_key()
                    .and_then(|vk| op.verify(&vk))
                    .is_err()
                {
                    continue;
                }
                if rotations.contains_key(&id) || rotations.len() < MAX_CHECKPOINT_ROTATIONS {
                    rotations.insert(id, op.clone());
                }
            }
            Body::HostRemove(host_id) => {
                record_host_removal(
                    root_state,
                    op,
                    &[*host_id],
                    extra_keys,
                    &mut host_removals,
                    &mut host_removal_keys,
                );
            }
            Body::Remove(remove) if !remove.also_hosts.is_empty() => {
                record_host_removal(
                    root_state,
                    op,
                    &remove.also_hosts,
                    extra_keys,
                    &mut host_removals,
                    &mut host_removal_keys,
                );
            }
            _ => {}
        }
    }
    // Keep only tombstone keys still referenced by a retained host-removal proof.
    host_removal_keys.retain(|signer, _| {
        root_state.tombstones.contains(signer)
            && host_removals.values().any(|op| op.signer() == *signer)
    });
    (links, rotations, host_removals, host_removal_keys)
}

fn record_host_removal(
    root_state: &State,
    op: &Op,
    hosts: &[HostId],
    extra_keys: &BTreeMap<MemberId, [u8; 33]>,
    host_removals: &mut BTreeMap<HostId, Op>,
    host_removal_keys: &mut BTreeMap<MemberId, [u8; 33]>,
) {
    if !hosts.iter().any(|h| root_state.hosts.contains_key(h)) {
        return;
    }
    let signer = op.signer();
    let tombstone_key = if let Some(member) = root_state.members.get(&signer) {
        if op.unsigned().seq > member.seq
            || member
                .bundle
                .verifying_key()
                .and_then(|vk| op.verify(&vk))
                .is_err()
        {
            return;
        }
        None
    } else if root_state.tombstones.contains(&signer) {
        let Some(raw) = extra_keys.get(&signer) else {
            return;
        };
        if MemberId(sha256(&[raw])) != signer {
            return;
        }
        let Ok(vk) = VerifyingKey::from_sec1_bytes(raw) else {
            return;
        };
        if op.verify(&vk).is_err() {
            return;
        }
        Some(*raw)
    } else {
        return;
    };
    let mut inserted = false;
    for &host_id in hosts {
        if !root_state.hosts.contains_key(&host_id) {
            continue;
        }
        let replace = host_removals.get(&host_id).is_none_or(|prev| {
            op.signer() != prev.signer() || op.unsigned().seq >= prev.unsigned().seq
        });
        if replace
            && (host_removals.contains_key(&host_id)
                || host_removals.len() < MAX_CHECKPOINT_HOST_REMOVALS)
        {
            host_removals.insert(host_id, op.clone());
            inserted = true;
        }
    }
    if inserted && let Some(raw) = tombstone_key {
        host_removal_keys.insert(signer, raw);
    }
}
