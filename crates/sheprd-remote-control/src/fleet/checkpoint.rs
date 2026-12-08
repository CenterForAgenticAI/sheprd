//! Automatic and on-demand fleet log checkpointing, pruning, and safe
//! checkpoint adoption for the daemon.

use super::{Error, Fleet, Inner, Result, suspensions};
use crate::control::fleet::{
    Body, Inserted, Kind, Log, MAX_CHECKPOINTS_PER_SIGNER, MemberId, Op, Unsigned,
};
use p256::ecdsa::SigningKey;

/// Whether `me` is a live computer member in `log` and therefore permitted to
/// sign a checkpoint.
pub(super) fn can_checkpoint(log: &Log, me: MemberId) -> bool {
    log.state()
        .members
        .get(&me)
        .is_some_and(|member| member.bundle.kind == Kind::Computer)
}

/// Drafts `body` for `me`, ensuring its sequence number never reuses one
/// already signed before adopting a peer's checkpoint.
pub(super) fn draft_with_floor(
    log: &Log,
    me: MemberId,
    now_ms: u64,
    body: Body,
    last_seq: u64,
) -> Unsigned {
    let mut unsigned = log.draft(me, now_ms, body);
    unsigned.seq = unsigned.seq.max(last_seq.saturating_add(1));
    unsigned
}

/// Signs one or more checkpoints (multiple only when `heads.len() > MAX_PARENTS`)
/// and prunes `log` to the resulting checkpoint. Returns `Ok(true)` if the log
/// was pruned, or `Ok(false)` when it holds no operations to compact.
pub(super) fn checkpoint_log(
    log: &mut Log,
    me: MemberId,
    key: &SigningKey,
    now_ms: u64,
    last_seq: &mut u64,
) -> Result<bool> {
    if log.ops().next().is_none() {
        return Ok(false);
    }
    if !can_checkpoint(log, me) {
        return Err(crate::control::fleet::Error::Permission.into());
    }
    for _ in 0..MAX_CHECKPOINTS_PER_SIGNER {
        let mut unsigned = log.checkpoint_draft(me, now_ms)?;
        unsigned.seq = unsigned.seq.max(last_seq.saturating_add(1));
        let op = unsigned.sign(key)?;
        let id = op.id();
        let seq = op.unsigned().seq;
        match log.insert(op, now_ms)? {
            Inserted::Applied | Inserted::Known => {}
            Inserted::Pending => return Err(Error::NotApplied),
        }
        *last_seq = (*last_seq).max(seq);
        if log.prune(&id).is_ok() {
            return Ok(true);
        }
    }
    Err(crate::control::fleet::Error::Checkpoint.into())
}

/// Prepares `draft` before signing `bodies`: when `draft` is at capacity for
/// `bodies` (or past the proactive threshold for a non-removal write) and this
/// computer is a live computer member, checkpoints and prunes `draft` first so
/// the newly signed operations land after the checkpoint root.
pub(super) fn ensure_room_before_sign(
    draft: &mut Log,
    bodies: &[Body],
    me: MemberId,
    key: &SigningKey,
    now_ms: u64,
    last_seq: &mut u64,
) -> Result<()> {
    let all_removals = bodies.iter().all(|body| matches!(body, Body::Remove(_)));
    if all_removals || !can_checkpoint(draft, me) {
        return Ok(());
    }
    if draft.would_overflow_for(bodies) || draft.needs_checkpoint() {
        let _ = checkpoint_log(draft, me, key, now_ms, last_seq)?;
    }
    Ok(())
}

/// Highest sequence number `me` has used in `log`, across both `state` and `ops`.
fn highest_seq(log: &Log, me: MemberId) -> u64 {
    let from_state = log
        .state()
        .members
        .get(&me)
        .map_or(0, |member| member.seq);
    let from_ops = log
        .ops()
        .filter(|op| op.signer() == me)
        .map(|op| op.unsigned().seq)
        .max()
        .unwrap_or(0);
    from_state.max(from_ops)
}

impl Fleet {
    /// Signs a checkpoint covering the current log, prunes superseded history,
    /// and persists it. Returns `Ok(true)` if pruned, `Ok(false)` if the log
    /// already had no operations to compact. Blocking.
    pub(crate) fn checkpoint(&self, now_ms: u64) -> Result<bool> {
        let mut inner = self.inner();
        let Some(log) = inner.log.as_ref() else {
            return Err(Error::NoFleet);
        };
        let mut draft = log.clone();
        let mut next_seq = inner.last_seq.max(highest_seq(&draft, self.me));
        let pruned = checkpoint_log(&mut draft, self.me, &self.key, now_ms, &mut next_seq)?;
        if !pruned {
            return Ok(false);
        }
        let kept_log = inner.log.replace(draft);
        let kept_seq = std::mem::replace(&mut inner.last_seq, next_seq);
        if let Err(error) = self.save(&inner) {
            inner.log = kept_log;
            inner.last_seq = kept_seq;
            return Err(error);
        }
        drop(inner);
        self.bump();
        Ok(true)
    }

    /// Runs a proactive checkpoint during `Fleet::tick` when this computer's
    /// staggered threshold has been reached and no operations are pending.
    pub(super) fn maybe_proactive_checkpoint(&self, inner: &mut Inner, now_ms: u64) -> bool {
        let Some(log) = inner.log.as_ref() else {
            return false;
        };
        if log.pending() > 0 || !log.needs_proactive_checkpoint(self.me) {
            return false;
        }
        if suspensions::suspended(inner, log, now_ms).contains(&self.me) {
            return false;
        }
        let mut draft = log.clone();
        let mut next_seq = inner.last_seq.max(highest_seq(&draft, self.me));
        match checkpoint_log(&mut draft, self.me, &self.key, now_ms, &mut next_seq) {
            Ok(true) => {
                inner.log = Some(draft);
                inner.last_seq = next_seq;
                true
            }
            Ok(false) => false,
            Err(error) => {
                tracing::warn!(%error, "could not proactively checkpoint fleet log");
                false
            }
        }
    }

    /// Attempts to adopt an incoming checkpoint snapshot into an existing log.
    /// Refuses checkpoints signed by currently suspended members and records
    /// `inner.last_seq` before adoption so this computer never reuses a
    /// sequence number. Returns `1` if the checkpoint was refused, `0`
    /// otherwise.
    pub(super) fn apply_incoming_checkpoint(
        &self,
        inner: &mut Inner,
        checkpoint: Option<(Op, Vec<u8>)>,
        now_ms: u64,
    ) -> usize {
        let Some((cp, state)) = checkpoint else {
            return 0;
        };
        let Some(log) = inner.log.as_ref() else {
            return 0;
        };
        if suspensions::suspended(inner, log, now_ms).contains(&cp.signer()) {
            return 1;
        }
        let our_seq = highest_seq(log, self.me);
        let Some(log) = inner.log.as_mut() else {
            return 0;
        };
        match log.adopt_checkpoint(cp, &state, now_ms) {
            Ok(true) => {
                inner.last_seq = inner.last_seq.max(our_seq);
                0
            }
            Ok(false) => 0,
            Err(_) => 1,
        }
    }
}
