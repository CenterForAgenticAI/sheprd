//! Automatic checkpoint drafting, threshold checks, and safe checkpoint
//! adoption across peers.

use super::{
    Body, Error, Kind, Log, MAX_MEMBERSHIP_OPS, MAX_OPS, MAX_PARENTS, MAX_SKEW_MS, MemberId, Op,
    OpId, Result, Unsigned, fold::fold, graph::Bits,
};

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
    /// for its signer and its state causally covers every live member's state,
    /// every held operation of every member still live in `checkpoint`, every
    /// tombstone, every equivocation flag, and every live or verified-pending
    /// removal held here—guaranteeing no verified `Access`, `Rotate`,
    /// `HostAdd`, `HostRemove`, `Link`, `Admit`, or `Remove` is ever dropped.
    pub fn adopt_checkpoint(&mut self, checkpoint: Op, state: &[u8], now_ms: u64) -> Result<bool> {
        let id = checkpoint.id();
        if self.root.as_ref().is_some_and(|root| root.id() == id) {
            return Ok(false);
        }
        if self.ops.contains_key(&id) {
            return match self.prune(&id) {
                Ok(()) => Ok(true),
                Err(Error::Checkpoint) => Ok(false),
                Err(error) => Err(error),
            };
        }
        let Some((next, _)) = self.validate_checkpoint_adoption(checkpoint, state, None, now_ms)?
        else {
            return Ok(false);
        };
        *self = next;
        Ok(true)
    }

    /// Validates adopting `(checkpoint, state)` while allowing `rebase_signer`
    /// (this computer itself) to have unseen operations in `self.ops` that the
    /// caller will atomically re-sign on top of the returned `Log`.
    ///
    /// Every other member's operations, `self.base` (for all members including
    /// `rebase_signer`), tombstones, equivocations, and live/verified-pending
    /// removals must already be covered by `checkpoint`.
    ///
    /// Returns:
    /// - `Ok(None)` when already at this root or stale (`seq <= our_signer.seq`),
    /// - `Ok(Some((next, own_unseen_ops)))` with `rebase_signer`'s unseen
    ///   non-checkpoint operations in topological order ready to re-sign, or
    /// - `Err(_)` when the checkpoint is invalid, untrusted, or would drop
    ///   unreconcilable state.
    pub fn plan_checkpoint_adoption(
        &self,
        checkpoint: Op,
        state: &[u8],
        rebase_signer: Option<MemberId>,
        now_ms: u64,
    ) -> Result<Option<(Log, Vec<Op>)>> {
        self.validate_checkpoint_adoption(checkpoint, state, rebase_signer, now_ms)
    }

    fn validate_checkpoint_adoption(
        &self,
        checkpoint: Op,
        state: &[u8],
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
        let next = Self::from_checkpoint(checkpoint, state)?;
        if next.fleet != self.fleet {
            return Err(Error::Fleet);
        }
        let Some(root) = next.root.as_ref() else {
            return Err(Error::Checkpoint);
        };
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
        // Never drop any operation baked into `self.base` (which is no longer
        // in `self.ops` and therefore cannot be rebased) or any live member's
        // state other than `rebase_signer`.
        for (member_id, base_member) in &self.base.members {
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
                // Allow a member admitted offline by `rebase_signer` that has
                // not signed anything yet, provided its `Body::Admit` is still
                // in `self.ops` and will be re-signed onto `next`.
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
            if Some(*member_id) != rebase_signer && next_member.seq < our_member.seq {
                return Err(Error::Checkpoint);
            }
        }
        // Check `access_rev` floor across `self.base` and every non-rebased
        // operation so no third member's `Access` revision is ever rolled back.
        let mut required_access_rev = self.base.access_rev;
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
        // Collect every held operation not yet covered by `next`: any unseen
        // operation from a live member other than `rebase_signer` refuses
        // adoption; `rebase_signer`'s own unseen non-checkpoint operations are
        // returned in graph order so the daemon can re-sign them atomically on
        // top of `next`.
        let mut own_unseen = Vec::new();
        for op in self.missing_for(&[]) {
            let signer = op.signer();
            if next.state.tombstones.contains(&signer) {
                continue;
            }
            let Some(next_member) = next.state.members.get(&signer) else {
                // Signer is neither live nor tombstoned in `next`: only safe
                // if this op was already voided / signer wasn't live in `self`.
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
                own_unseen.push(op.clone());
            }
        }
        Ok(Some((next, own_unseen)))
    }
}
