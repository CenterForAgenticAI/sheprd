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
            && self.heads.iter().all(|head| unsigned.parents.contains(head))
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
    /// `now_ms`. Returns `Ok(true)` if the log moved to the checkpoint,
    /// `Ok(false)` if the checkpoint is already held, stale, or loses a
    /// deterministic concurrent-checkpoint tie-break, and `Err(_)` if the
    /// checkpoint is invalid, untrusted, resurrects a tombstone, or drops a
    /// live removal.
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
            return Ok(false);
        }
        if let Some(current_root) = self.root.as_ref() {
            let saw_current = next
                .base
                .members
                .get(&current_root.signer())
                .is_some_and(|member| member.seq >= current_root.unsigned().seq)
                || next.base.tombstones.contains(&current_root.signer());
            if !saw_current {
                let next_rank = (
                    next.base.tombstones.len(),
                    root.unsigned().issued_ms,
                    root.id(),
                );
                let current_rank = (
                    self.state.tombstones.len(),
                    current_root.unsigned().issued_ms,
                    current_root.id(),
                );
                if next_rank <= current_rank {
                    return Ok(false);
                }
            }
        }
        // Never resurrect any tombstoned member.
        if self.state.tombstones.iter().any(|tombstone| {
            !next.state.tombstones.contains(tombstone) || next.state.members.contains_key(tombstone)
        }) {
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
        *self = next;
        Ok(true)
    }
}
