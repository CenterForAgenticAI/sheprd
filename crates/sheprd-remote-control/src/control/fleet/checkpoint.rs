//! Automatic checkpoint drafting, threshold checks, and safe checkpoint
//! adoption across peers.

use super::{
    Body, Error, FleetId, HostId, HostKind, Kind, Log, MAX_MEMBERSHIP_OPS, MAX_OPS, MAX_PARENTS,
    MAX_SKEW_MS, MemberId, Op, OpId, Result, State, Unsigned,
    fold::fold,
    graph::Bits,
    sync::{MAX_CHECKPOINT_HOST_REMOVALS, MAX_CHECKPOINT_LINKS, MAX_CHECKPOINT_ROTATIONS},
};
use p256::ecdsa::VerifyingKey;
use std::collections::{BTreeMap, BTreeSet};

/// Borrowed slices of verified root proofs accompanying a checkpoint snapshot.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckpointProofs<'a> {
    pub links: &'a [Op],
    pub rotations: &'a [Op],
    pub host_removals: &'a [Op],
}

type RootProofs = (
    BTreeMap<(MemberId, HostId), Op>,
    BTreeMap<MemberId, Op>,
    BTreeMap<HostId, Op>,
);

/// Non-removal, non-checkpoint operations at which proactive checkpointing
/// begins (75% of [`MAX_OPS`]).
pub const CHECKPOINT_OPS_THRESHOLD: usize = MAX_OPS * 3 / 4;
/// Costly membership operations at which proactive checkpointing begins
/// (75% of [`MAX_MEMBERSHIP_OPS`]).
pub const CHECKPOINT_MEMBERSHIP_THRESHOLD: usize = MAX_MEMBERSHIP_OPS * 3 / 4;

/// Per-rank stagger in proactive checkpoint thresholds across live computer
/// members so one computer checkpoints and propagates before others race.
const STAGGER_OPS_STEP: usize = 64;
const STAGGER_MEMBERSHIP_STEP: usize = 8;
const MAX_PROACTIVE_OPS: usize = MAX_OPS - 64;
const MAX_PROACTIVE_MEMBERSHIP: usize = MAX_MEMBERSHIP_OPS - 8;

impl Log {
    /// Counts `(ops, membership)` held against [`MAX_OPS`] and
    /// [`MAX_MEMBERSHIP_OPS`], matching `Log::over_caps`.
    #[must_use]
    pub fn counted_ops(&self) -> (usize, usize) {
        let mut ops = 0;
        let mut membership = 0;
        for op in self.ops.values() {
            if matches!(op.body(), Body::Remove(_) | Body::Checkpoint(_)) {
                continue;
            }
            ops += 1;
            if op.body().membership() {
                membership += 1;
            }
        }
        (ops, membership)
    }

    /// Whether the log has reached the proactive checkpoint threshold.
    #[must_use]
    pub fn needs_checkpoint(&self) -> bool {
        let (ops, membership) = self.counted_ops();
        ops >= CHECKPOINT_OPS_THRESHOLD || membership >= CHECKPOINT_MEMBERSHIP_THRESHOLD
    }

    /// Whether `signer` should proactively checkpoint in background ticks,
    /// staggered by deterministic rank among live computer members so one
    /// member checkpoints first while others automatically take over if it
    /// is offline.
    #[must_use]
    pub fn needs_proactive_checkpoint(&self, signer: MemberId) -> bool {
        let Some(rank) = self
            .state
            .members
            .iter()
            .filter(|(_, member)| member.bundle.kind == Kind::Computer)
            .position(|(id, _)| *id == signer)
        else {
            return false;
        };
        let (ops, membership) = self.counted_ops();
        let ops_threshold = CHECKPOINT_OPS_THRESHOLD
            .saturating_add(rank.saturating_mul(STAGGER_OPS_STEP))
            .min(MAX_PROACTIVE_OPS);
        let membership_threshold = CHECKPOINT_MEMBERSHIP_THRESHOLD
            .saturating_add(rank.saturating_mul(STAGGER_MEMBERSHIP_STEP))
            .min(MAX_PROACTIVE_MEMBERSHIP);
        ops >= ops_threshold || membership >= membership_threshold
    }

    /// Whether adding `bodies` would exceed [`MAX_OPS`] or
    /// [`MAX_MEMBERSHIP_OPS`]. Removals and checkpoints bypass those bounds.
    #[must_use]
    pub fn would_overflow_for(&self, bodies: &[Body]) -> bool {
        let mut add_ops = 0usize;
        let mut add_membership = 0usize;
        for body in bodies {
            if matches!(body, Body::Remove(_) | Body::Checkpoint(_)) {
                continue;
            }
            add_ops += 1;
            if body.membership() {
                add_membership += 1;
            }
        }
        if add_ops == 0 {
            return false;
        }
        let (ops, membership) = self.counted_ops();
        ops.saturating_add(add_ops) > MAX_OPS
            || (add_membership > 0
                && membership.saturating_add(add_membership) > MAX_MEMBERSHIP_OPS)
    }

    /// Whether adding a single `body` would exceed [`MAX_OPS`] or
    /// [`MAX_MEMBERSHIP_OPS`].
    #[must_use]
    pub fn is_at_capacity_for(&self, body: &Body) -> bool {
        self.would_overflow_for(std::slice::from_ref(body))
    }

    /// Drafts a valid `Body::Checkpoint` operation for `signer` at
    /// `issued_ms`, hashing the exact ancestor state of the drafted parents
    /// (even when `self.heads.len() > MAX_PARENTS`).
    pub fn checkpoint_draft(&self, signer: MemberId, issued_ms: u64) -> Result<Unsigned> {
        let mut unsigned = self.draft(signer, issued_ms, Body::Checkpoint([0; 32]));
        let hash = if self.heads.len() <= MAX_PARENTS
            && unsigned.parents.len() == self.heads.len()
            && self
                .heads
                .iter()
                .all(|head| unsigned.parents.contains(head))
        {
            self.state.hash()?
        } else {
            let graph = self.graph()?;
            let folder = self.folder(&graph)?;
            let mut ancestors = Bits::new(graph.len());
            for parent in &unsigned.parents {
                if let Some(&position) = graph.index.get(parent) {
                    ancestors.union(&graph.ancestors[position]);
                    ancestors.insert(position);
                }
            }
            let state = fold(&folder, &ancestors, &self.base);
            state.hash()?
        };
        unsigned.body = Body::Checkpoint(hash);
        Ok(unsigned)
    }

    /// Like [`Log::from_checkpoint`], also retaining verified `Body::Link`,
    /// `Body::Rotate`, and host-removal proofs matching the checkpoint's
    /// committed state so peers and phones can forward the checkpoint without
    /// losing them.
    pub fn from_checkpoint_with_proofs(
        checkpoint: Op,
        state: &[u8],
        proofs: CheckpointProofs<'_>,
    ) -> Result<Self> {
        let mut log = Self::from_checkpoint(checkpoint, state)?;
        log.merge_root_proofs(proofs);
        Ok(log)
    }

    /// Verified phone-signed `Body::Link` proofs retained for [`Self::root`]'s
    /// committed state (unchanged by post-root operations until the root is
    /// replaced).
    pub fn root_link_proofs(&self) -> impl Iterator<Item = &Op> {
        self.root_links.values()
    }

    /// Verified member-signed `Body::Rotate` proofs retained for
    /// [`Self::root`]'s committed state (unchanged by post-root operations
    /// until the root is replaced).
    pub fn root_rotation_proofs(&self) -> impl Iterator<Item = &Op> {
        self.root_rotations.values()
    }

    /// Deduplicated verified `Body::HostRemove` / `Body::Remove { also_hosts }`
    /// proofs retained for hosts still live in [`Self::root`]'s committed state.
    #[must_use]
    pub fn root_host_removal_proofs(&self) -> Vec<&Op> {
        let mut seen = BTreeSet::new();
        self.root_host_removals
            .values()
            .filter(|op| seen.insert(op.id()))
            .collect()
    }

    /// Merges verified `Body::Link`, `Body::Rotate`, and host-removal proofs
    /// matching [`Self::root`]'s committed state. Returns whether any proof
    /// was added or updated.
    pub fn merge_root_proofs(&mut self, proofs: CheckpointProofs<'_>) -> bool {
        let Some(root) = self.root.as_ref() else {
            return false;
        };
        let Ok(root_state) = self.state_at(&root.id()) else {
            return false;
        };
        let (links, rotations, host_removals) = collect_root_proofs(
            self.fleet,
            &root_state,
            proofs
                .links
                .iter()
                .chain(proofs.rotations.iter())
                .chain(proofs.host_removals.iter())
                .chain(self.root_links.values())
                .chain(self.root_rotations.values())
                .chain(self.root_host_removals.values()),
        );
        let changed = links != self.root_links
            || rotations != self.root_rotations
            || host_removals != self.root_host_removals;
        self.root_links = links;
        self.root_rotations = rotations;
        self.root_host_removals = host_removals;
        changed
    }

    pub(super) fn collect_pruned_proofs(&self, pre_root: &State, dropped: &[OpId]) -> RootProofs {
        collect_root_proofs(
            self.fleet,
            pre_root,
            self.root_links
                .values()
                .chain(self.root_rotations.values())
                .chain(self.root_host_removals.values())
                .chain(dropped.iter().filter_map(|id| self.ops.get(id))),
        )
    }

    /// The pruned checkpoint operation and the canonical bytes of the state
    /// it commits to, if this log has been pruned to a checkpoint.
    pub fn checkpoint_snapshot(&self) -> Result<Option<(Op, Vec<u8>)>> {
        let Some(root) = self.root.as_ref() else {
            return Ok(None);
        };
        let state = self.state_at(&root.id())?.encode()?;
        Ok(Some((root.clone(), state)))
    }

    /// Whether a peer whose heads are `caller_heads` needs this log's
    /// checkpoint snapshot: true when this log is pruned to a checkpoint
    /// and the caller names no operation (including the root) held here.
    #[must_use]
    pub fn needs_checkpoint_for(&self, caller_heads: &[OpId]) -> bool {
        self.root.is_some() && caller_heads.iter().all(|head| self.get(head).is_none())
    }

    /// Safely adopts a peer's pruned checkpoint `(checkpoint, state)` at
    /// `now_ms`.
    ///
    /// Adoption succeeds (`Ok(true)`) only when `checkpoint` is strictly newer
    /// for its signer, causally covers every live member's pre-checkpoint
    /// state and held operations (resolving identical-history concurrent
    /// checkpoints deterministically by checkpoint id), preserves every
    /// tombstone, equivocation flag, and live or verified-pending removal, and
    /// passes principal verification on `links`, `rotations`, CA-signed host
    /// records, and `access` registers.
    pub fn adopt_checkpoint(&mut self, checkpoint: Op, state: &[u8], now_ms: u64) -> Result<bool> {
        self.adopt_checkpoint_with_proofs(checkpoint, state, CheckpointProofs::default(), now_ms)
    }

    /// Like [`Log::adopt_checkpoint`], verifying any new or changed phone
    /// `state.links` entries, member `state.members[m].bundle` rotations, and
    /// host removal/re-addition resets against the supplied signed proofs.
    pub fn adopt_checkpoint_with_proofs(
        &mut self,
        checkpoint: Op,
        state: &[u8],
        proofs: CheckpointProofs<'_>,
        now_ms: u64,
    ) -> Result<bool> {
        let id = checkpoint.id();
        if self.root.as_ref().is_some_and(|root| root.id() == id) {
            self.merge_root_proofs(proofs);
            return Ok(false);
        }
        if self.ops.contains_key(&id) {
            return match self.prune(&id) {
                Ok(()) => {
                    self.merge_root_proofs(proofs);
                    Ok(true)
                }
                Err(Error::Checkpoint) => Ok(false),
                Err(error) => Err(error),
            };
        }
        let Some((next, _)) =
            self.validate_checkpoint_adoption(checkpoint, state, proofs, None, now_ms)?
        else {
            return Ok(false);
        };
        *self = next;
        Ok(true)
    }

    /// Validates adopting `(checkpoint, state)` with optional signed
    /// [`CheckpointProofs`] while allowing `rebase_signer` (this computer
    /// itself) to have unseen operations in `self.ops` that the caller will
    /// atomically re-sign on top of the returned `Log`.
    ///
    /// Returns:
    /// - `Ok(None)` when already at this root, stale (`seq <= our_signer.seq`),
    ///   or losing a deterministic identical-history concurrent-checkpoint
    ///   tie-break,
    /// - `Ok(Some((next, own_unseen_ops)))` with `rebase_signer`'s unseen
    ///   non-checkpoint operations in topological order ready to re-sign, or
    /// - `Err(_)` when the checkpoint is invalid, untrusted, or would drop
    ///   unreconcilable state.
    pub fn plan_checkpoint_adoption(
        &self,
        checkpoint: Op,
        state: &[u8],
        proofs: CheckpointProofs<'_>,
        rebase_signer: Option<MemberId>,
        now_ms: u64,
    ) -> Result<Option<(Log, Vec<Op>)>> {
        self.validate_checkpoint_adoption(checkpoint, state, proofs, rebase_signer, now_ms)
    }

    fn validate_checkpoint_adoption(
        &self,
        checkpoint: Op,
        state: &[u8],
        proofs: CheckpointProofs<'_>,
        rebase_signer: Option<MemberId>,
        now_ms: u64,
    ) -> Result<Option<(Log, Vec<Op>)>> {
        let id = checkpoint.id();
        if self.root.as_ref().is_some_and(|root| root.id() == id) {
            return Ok(None);
        }
        if checkpoint.unsigned().issued_ms > now_ms.saturating_add(MAX_SKEW_MS) {
            return Err(Error::Future);
        }
        let mut next = Self::from_checkpoint(checkpoint, state)?;
        if next.fleet != self.fleet {
            return Err(Error::Fleet);
        }
        let Some(root) = next.root.as_ref() else {
            return Err(Error::Checkpoint);
        };
        let next_pre = next.state_at(&root.id())?;
        let our_signer = self
            .state
            .members
            .get(&root.signer())
            .ok_or(Error::Signer)?;
        if our_signer.bundle.kind != Kind::Computer {
            return Err(Error::Permission);
        }
        root.verify(&our_signer.bundle.verifying_key()?)?;
        if root.unsigned().seq <= our_signer.seq {
            return Ok(None);
        }
        // Reconcile against our pre-checkpoint state (excluding our local
        // `self.root` checkpoint's own no-op seq bump) so two disconnected
        // computers that compacted identical history—or where one is strictly
        // ahead—converge cleanly instead of deadlocking.
        let our_pre_root = match self.root.as_ref() {
            Some(current_root) => {
                let pre = self.state_at(&current_root.id())?;
                if pre == next_pre && root.id() <= current_root.id() {
                    return Ok(None);
                }
                pre
            }
            None => self.base.clone(),
        };
        // Never resurrect any tombstoned member.
        if self.state.tombstones.iter().any(|tombstone| {
            !next.state.tombstones.contains(tombstone) || next.state.members.contains_key(tombstone)
        }) {
            return Err(Error::Checkpoint);
        }
        // Never clear an equivocation flag.
        if !self.state.equivocating.is_subset(&next.state.equivocating) {
            return Err(Error::Checkpoint);
        }
        // Never drop an in-log or verified-pending removal signed by a member
        // that is live in our current state.
        for op in self.ops.values() {
            if let Body::Remove(remove) = op.body()
                && self.state.members.contains_key(&op.signer())
                && remove
                    .targets()
                    .any(|target| next.state.members.contains_key(target))
            {
                return Err(Error::Checkpoint);
            }
        }
        if self.pending_removals().iter().any(|(_, targets)| {
            targets
                .iter()
                .any(|target| next.state.members.contains_key(target))
        }) {
            return Err(Error::Checkpoint);
        }
        // Never drop any non-checkpoint operation baked into our pre-root
        // base (which is no longer in `self.ops` and cannot be rebased) or any
        // live member's state other than `rebase_signer` (and `self.root`'s own
        // no-op checkpoint seq bump when `self.ops` has no later ops by that
        // signer).
        let current_root_signer = self.root.as_ref().map(Op::signer);
        let current_root_seq = self.root.as_ref().map(|r| r.unsigned().seq);
        for (member_id, base_member) in &our_pre_root.members {
            if next.state.tombstones.contains(member_id) {
                continue;
            }
            let Some(next_member) = next.state.members.get(member_id) else {
                return Err(Error::Checkpoint);
            };
            if next_member.seq < base_member.seq {
                return Err(Error::Checkpoint);
            }
        }
        for (member_id, our_member) in &self.state.members {
            if next.state.tombstones.contains(member_id) {
                continue;
            }
            let Some(next_member) = next.state.members.get(member_id) else {
                let rebasable_admit = rebase_signer.is_some()
                    && our_member.seq == 0
                    && our_member.admitted_by == rebase_signer
                    && self.ops.values().any(|op| {
                        Some(op.signer()) == rebase_signer
                            && matches!(op.body(), Body::Admit(admit) if admit.bundle.id() == *member_id)
                    });
                if rebasable_admit {
                    continue;
                }
                return Err(Error::Checkpoint);
            };
            let required_seq = if Some(*member_id) == current_root_signer
                && Some(our_member.seq) == current_root_seq
            {
                our_pre_root.members.get(member_id).map_or(0, |m| m.seq)
            } else {
                our_member.seq
            };
            if Some(*member_id) != rebase_signer && next_member.seq < required_seq {
                return Err(Error::Checkpoint);
            }
        }
        // Check `access_rev` floor across `our_pre_root` and every non-rebased
        // operation so no third member's `Access` revision is ever rolled back.
        let mut required_access_rev = our_pre_root.access_rev;
        for op in self.ops.values() {
            if let Body::Access(access) = op.body()
                && Some(op.signer()) != rebase_signer
                && !next.state.tombstones.contains(&op.signer())
            {
                required_access_rev = required_access_rev.max(access.rev);
            }
        }
        if next.state.access_rev < required_access_rev {
            return Err(Error::Checkpoint);
        }
        // Verify principal-owned state invariants in `next.state` so a
        // compromised checkpoint signer cannot forge phone links, member
        // bundle rotations, CA-signed host records, or invalid access/routes.
        self.verify_adopted_state(&next, &our_pre_root, proofs, rebase_signer)?;
        // Collect every held operation not yet covered by `next`: any unseen
        // operation from a live member other than `rebase_signer` refuses
        // adoption; `rebase_signer`'s own unseen non-checkpoint operations are
        // returned in graph order so the daemon can re-sign them atomically on
        // top of `next`.
        let held_ops = self.missing_for(&[]);
        let mut own_unseen = Vec::new();
        for op in &held_ops {
            let signer = op.signer();
            if next.state.tombstones.contains(&signer) {
                continue;
            }
            let Some(next_member) = next.state.members.get(&signer) else {
                if self.state.members.contains_key(&signer) {
                    return Err(Error::Checkpoint);
                }
                continue;
            };
            if op.unsigned().seq <= next_member.seq {
                continue;
            }
            if Some(signer) != rebase_signer {
                return Err(Error::Checkpoint);
            }
            if !matches!(op.body(), Body::Checkpoint(_)) {
                own_unseen.push((*op).clone());
            }
        }
        let (root_links, root_rotations, root_host_removals) = collect_root_proofs(
            next.fleet,
            &next_pre,
            self.root_links
                .values()
                .chain(self.root_rotations.values())
                .chain(self.root_host_removals.values())
                .chain(held_ops)
                .chain(proofs.links.iter())
                .chain(proofs.rotations.iter())
                .chain(proofs.host_removals.iter()),
        );
        next.root_links = root_links;
        next.root_rotations = root_rotations;
        next.root_host_removals = root_host_removals;
        Ok(Some((next, own_unseen)))
    }

    fn verify_adopted_state(
        &self,
        next: &Log,
        our_pre_root: &State,
        proofs: CheckpointProofs<'_>,
        rebase_signer: Option<MemberId>,
    ) -> Result<()> {
        let next_state = next.state();
        for (id, member) in &next_state.members {
            if member.bundle.id() != *id || member.rotated > member.seq {
                return Err(Error::Checkpoint);
            }
            if let Some(old) = self.state.members.get(id) {
                if member.bundle.kind != old.bundle.kind {
                    return Err(Error::Checkpoint);
                }
                let rebasable_rotate = Some(*id) == rebase_signer
                    && member.rotated < old.rotated
                    && our_pre_root
                        .members
                        .get(id)
                        .is_none_or(|base| member.rotated >= base.rotated)
                    && self.ops.values().any(|op| {
                        op.signer() == *id
                            && op.unsigned().seq == old.rotated
                            && op.unsigned().seq > member.seq
                            && matches!(op.body(), Body::Rotate(_))
                    });
                if rebasable_rotate {
                    // Ensure `next`'s pre-rotation bundle matches a known
                    // genuine bundle of `id` rather than a forged one.
                    let known_bundle = our_pre_root
                        .members
                        .get(id)
                        .is_some_and(|base| base.bundle == member.bundle)
                        || self.ops.values().any(|op| match op.body() {
                            Body::Found(b) => b.id() == *id && *b == member.bundle,
                            Body::Admit(a) => a.bundle.id() == *id && a.bundle == member.bundle,
                            Body::Rotate(b) => {
                                op.signer() == *id
                                    && op.unsigned().seq == member.rotated
                                    && *b == member.bundle
                            }
                            _ => false,
                        });
                    if !known_bundle {
                        return Err(Error::Checkpoint);
                    }
                    continue;
                }
                if member.rotated < old.rotated {
                    return Err(Error::Checkpoint);
                }
                if member.bundle != old.bundle {
                    if member.rotated <= old.rotated {
                        return Err(Error::Checkpoint);
                    }
                    let key = old.bundle.verifying_key()?;
                    let backed = proofs
                        .rotations
                        .iter()
                        .chain(self.root_rotations.values())
                        .chain(self.ops.values())
                        .any(|op| {
                            op.unsigned().fleet == self.fleet
                                && op.signer() == *id
                                && op.unsigned().seq == member.rotated
                                && matches!(op.body(), Body::Rotate(b) if *b == member.bundle)
                                && op.verify(&key).is_ok()
                        });
                    if !backed {
                        return Err(Error::Checkpoint);
                    }
                }
            }
        }
        for (host_id, host) in &next_state.hosts {
            if host.intro.id()? != *host_id || host.record.host != *host_id {
                return Err(Error::Checkpoint);
            }
            if host.intro.ca.is_some() {
                if !host
                    .intro
                    .vouches(&host.record, host.record_signature.as_ref())
                {
                    return Err(Error::Checkpoint);
                }
            } else if host.record.ssh_host_keys != host.intro.record.ssh_host_keys {
                // Plain (agent) host records may never alter the pinned SSH
                // host keys established by the host's intro (`routes::Pass::seen`).
                return Err(Error::Checkpoint);
            }
            if !host.held
                && !host.flagged
                && next_state
                    .routes
                    .get(&host.record.route)
                    .is_some_and(|owner| owner != host_id)
            {
                return Err(Error::Checkpoint);
            }
            if host.intro.kind == HostKind::Member
                && !next_state
                    .members
                    .get(&host.added_by)
                    .is_some_and(|m| m.bundle.kind == Kind::Computer)
            {
                return Err(Error::Checkpoint);
            }
            if let Some(old) = self.state.hosts.get(host_id) {
                if host.intro.kind != old.intro.kind {
                    return Err(Error::Checkpoint);
                }
                if old.intro.ca.is_some() && host.intro.ca != old.intro.ca {
                    return Err(Error::Checkpoint);
                }
                let host_reset =
                    self.is_fresh_host_removal(next_state, host_id, proofs.host_removals);
                let rebasable_reset =
                    self.is_rebasable_host_removal(next_state, host_id, rebase_signer);
                let baseline = if rebasable_reset {
                    our_pre_root.hosts.get(host_id)
                } else {
                    Some(old)
                };
                if old.intro.ca.is_none() {
                    let expected_keys = baseline
                        .map(|base| &base.intro.record.ssh_host_keys)
                        .unwrap_or(&old.intro.record.ssh_host_keys);
                    if host.intro.record.ssh_host_keys != *expected_keys
                        || host.record.ssh_host_keys != *expected_keys
                    {
                        // Never let an adopted checkpoint alter an existing plain
                        // host's pinned SSH host keys, even across re-addition.
                        return Err(Error::Checkpoint);
                    }
                }
                if let Some(base) = baseline
                    && !host_reset
                {
                    if base.intro.ca.is_none() && host.intro != base.intro {
                        return Err(Error::Checkpoint);
                    }
                    let rebasable_seen = !rebasable_reset
                        && rebase_signer.is_some()
                        && host.record.rev < base.record.rev
                        && our_pre_root
                            .hosts
                            .get(host_id)
                            .is_none_or(|pre| host.record.rev >= pre.record.rev)
                        && self.ops.values().any(|op| {
                            Some(op.signer()) == rebase_signer
                                && matches!(
                                    op.body(),
                                    Body::HostSeen(seen)
                                        if seen.record.host == *host_id
                                            && seen.record.rev == base.record.rev
                                )
                        });
                    if !rebasable_seen {
                        if host.record.rev < base.record.rev {
                            return Err(Error::Checkpoint);
                        }
                        // Equal-rev records with different contents are never
                        // applied by `routes::Pass::seen`.
                        if host.record.rev == base.record.rev && host.record != base.record {
                            return Err(Error::Checkpoint);
                        }
                    }
                }
            }
        }
        for ((phone_id, host_id), device_key) in &next_state.links {
            let Some(phone) = next_state.members.get(phone_id) else {
                return Err(Error::Checkpoint);
            };
            if phone.bundle.kind != Kind::Phone {
                return Err(Error::Checkpoint);
            }
            let Some(host) = next_state.hosts.get(host_id) else {
                return Err(Error::Checkpoint);
            };
            if host.intro.kind == HostKind::Agent {
                return Err(Error::Checkpoint);
            }
            if device_key.len() > 65 || VerifyingKey::from_sec1_bytes(device_key).is_err() {
                return Err(Error::Checkpoint);
            }
            if self.state.links.get(&(*phone_id, *host_id)) != Some(device_key) {
                let phone_key = phone.bundle.verifying_key()?;
                let backed = proofs
                    .links
                    .iter()
                    .chain(self.root_links.values())
                    .chain(self.ops.values())
                    .any(|op| {
                        op.unsigned().fleet == self.fleet
                            && op.signer() == *phone_id
                            && op.unsigned().seq <= phone.seq
                            && matches!(
                                op.body(),
                                Body::Link(link)
                                    if link.host == *host_id && link.device_key == *device_key
                            )
                            && op.verify(&phone_key).is_ok()
                    });
                if !backed {
                    return Err(Error::Checkpoint);
                }
            }
        }
        for ((host_id, member_id), reg) in &next_state.access {
            if !next_state.hosts.contains_key(host_id)
                || !next_state
                    .members
                    .get(member_id)
                    .is_some_and(|m| m.bundle.kind == Kind::Computer)
                || reg.rev > next_state.access_rev
            {
                return Err(Error::Checkpoint);
            }
        }
        for ((host_id, member_id), old_reg) in &self.state.access {
            if !old_reg.allow
                && next_state.hosts.contains_key(host_id)
                && next_state.members.contains_key(member_id)
            {
                let rebasable_deny = rebase_signer.is_some()
                    && our_pre_root
                        .access
                        .get(&(*host_id, *member_id))
                        .is_none_or(|base| base.allow)
                    && self.ops.values().any(|op| {
                        Some(op.signer()) == rebase_signer
                            && matches!(
                                op.body(),
                                Body::Access(access)
                                    if access.host == *host_id
                                        && access.member == *member_id
                                        && !access.allow
                                        && access.rev == old_reg.rev
                            )
                    });
                if rebasable_deny {
                    continue;
                }
                let flipped = match next_state.access.get(&(*host_id, *member_id)) {
                    None => {
                        next_state.access_rev <= old_reg.rev
                            && !self.is_fresh_host_removal(
                                next_state,
                                host_id,
                                proofs.host_removals,
                            )
                    }
                    Some(new_reg) => new_reg.allow && new_reg.rev <= old_reg.rev,
                };
                if flipped {
                    return Err(Error::Checkpoint);
                }
            }
        }
        for owner in next_state.routes.values() {
            if !next_state.hosts.contains_key(owner) {
                return Err(Error::Checkpoint);
            }
        }
        Ok(())
    }

    fn is_fresh_host_removal(
        &self,
        next_state: &State,
        host_id: &HostId,
        host_removal_proofs: &[Op],
    ) -> bool {
        host_removal_proofs.iter().any(|op| {
            if op.unsigned().fleet != self.fleet || !removes_host_op(op, host_id) {
                return false;
            }
            let signer = op.signer();
            if let Some(old_member) = self.state.members.get(&signer) {
                let within_next = match next_state.members.get(&signer) {
                    Some(next_member) => op.unsigned().seq <= next_member.seq,
                    None => next_state.tombstones.contains(&signer),
                };
                op.unsigned().seq > old_member.seq
                    && within_next
                    && old_member
                        .bundle
                        .verifying_key()
                        .and_then(|key| op.verify(&key))
                        .is_ok()
            } else if !self.state.tombstones.contains(&signer) {
                next_state.members.get(&signer).is_some_and(|next_member| {
                    op.unsigned().seq <= next_member.seq
                        && next_member
                            .bundle
                            .verifying_key()
                            .and_then(|key| op.verify(&key))
                            .is_ok()
                })
            } else {
                false
            }
        })
    }

    fn is_rebasable_host_removal(
        &self,
        next_state: &State,
        host_id: &HostId,
        rebase_signer: Option<MemberId>,
    ) -> bool {
        rebase_signer.is_some()
            && self.ops.values().any(|op| {
                Some(op.signer()) == rebase_signer
                    && next_state
                        .members
                        .get(&op.signer())
                        .is_some_and(|member| op.unsigned().seq > member.seq)
                    && removes_host_op(op, host_id)
            })
    }
}

fn removes_host_op(op: &Op, host_id: &HostId) -> bool {
    match op.body() {
        Body::HostRemove(removed) => removed == host_id,
        Body::Remove(remove) => remove.also_hosts.contains(host_id),
        _ => false,
    }
}

/// Collects verified `Body::Link`, `Body::Rotate`, and host-removal proofs
/// from `sources` matching `root_state`'s exact `links`, rotated `members`,
/// and live `hosts`.
fn collect_root_proofs<'a>(
    fleet: FleetId,
    root_state: &State,
    sources: impl Iterator<Item = &'a Op>,
) -> RootProofs {
    let mut links: BTreeMap<(MemberId, HostId), Op> = BTreeMap::new();
    let mut rotations: BTreeMap<MemberId, Op> = BTreeMap::new();
    let mut host_removals: BTreeMap<HostId, Op> = BTreeMap::new();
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
                record_host_removal(root_state, op, &[*host_id], &mut host_removals);
            }
            Body::Remove(remove) if !remove.also_hosts.is_empty() => {
                record_host_removal(root_state, op, &remove.also_hosts, &mut host_removals);
            }
            _ => {}
        }
    }
    (links, rotations, host_removals)
}

fn record_host_removal(
    root_state: &State,
    op: &Op,
    hosts: &[HostId],
    host_removals: &mut BTreeMap<HostId, Op>,
) {
    if !hosts.iter().any(|h| root_state.hosts.contains_key(h)) {
        return;
    }
    let Some(signer) = root_state
        .members
        .get(&op.signer())
        .filter(|m| op.unsigned().seq <= m.seq)
    else {
        return;
    };
    if signer
        .bundle
        .verifying_key()
        .and_then(|vk| op.verify(&vk))
        .is_err()
    {
        return;
    }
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
        }
    }
}
