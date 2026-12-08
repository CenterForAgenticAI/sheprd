//! Automatic and on-demand fleet log checkpointing, pruning, retained removal
//! and admission proofs, and safe checkpoint adoption (with atomic rebasing of
//! this computer's own unseen operations) for the daemon.

use super::{Error, Fleet, Holder, Inner, MAX_HELD_PER_PEER, Result, removals, suspensions};
use crate::control::fleet::{
    Body, HostId, HostKind, Inserted, Kind, Log, MAX_CHECKPOINTS_PER_SIGNER, MAX_OPS, MemberId, Op,
    Unsigned, access, sync,
};
use p256::ecdsa::SigningKey;
use std::collections::BTreeSet;

/// A signed `Body::Remove` operation retained after checkpoint pruning until
/// every live computer member and plain host has acknowledged it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RetainedRemoval {
    pub(crate) op: Op,
    /// Additional members removed alongside the explicitly named targets, for
    /// plain hosts' agents (`Message::Also`).
    pub(crate) also: BTreeSet<MemberId>,
}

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
/// the newly signed operations land after the checkpoint root. Returns whether
/// `draft` was pruned.
pub(super) fn ensure_room_before_sign(
    draft: &mut Log,
    bodies: &[Body],
    me: MemberId,
    key: &SigningKey,
    now_ms: u64,
    last_seq: &mut u64,
) -> Result<bool> {
    let all_removals = bodies.iter().all(|body| matches!(body, Body::Remove(_)));
    if all_removals || !can_checkpoint(draft, me) {
        return Ok(false);
    }
    if draft.would_overflow_for(bodies) || draft.needs_checkpoint() {
        return checkpoint_log(draft, me, key, now_ms, last_seq);
    }
    Ok(false)
}

/// Captures unacknowledged `Body::Remove` operations and pending-join
/// `Body::Admit` proofs from `before` before replacing `inner.log` with a
/// pruned log, then drops any retained entries that are already settled.
pub(super) fn retain_before_prune(inner: &mut Inner, before: &Log, after: &Log, me: MemberId) {
    let removed_by = before.removed_by().unwrap_or_default();
    for op in before.ops() {
        match op.body() {
            Body::Remove(_) => {
                if inner.retained_removals.len() >= MAX_HELD_PER_PEER
                    && !inner.retained_removals.contains_key(&op.id())
                {
                    continue;
                }
                let also: BTreeSet<MemberId> = access::also(&removed_by, std::slice::from_ref(op))
                    .into_iter()
                    .map(|(_, member)| member)
                    .collect();
                inner
                    .retained_removals
                    .entry(op.id())
                    .or_insert_with(|| RetainedRemoval {
                        op: op.clone(),
                        also,
                    });
            }
            Body::Admit(admit) => {
                let id = admit.bundle.id();
                if after.state().members.get(&id).is_some_and(|m| m.seq == 0) {
                    inner
                        .retained_admissions
                        .entry(id)
                        .or_insert_with(|| op.clone());
                }
            }
            Body::Link(link) => {
                let key = (op.signer(), link.host);
                if after.state().links.get(&key) == Some(&link.device_key) {
                    let replace = inner
                        .retained_links
                        .get(&key)
                        .is_none_or(|prev| op.unsigned().seq >= prev.unsigned().seq);
                    if replace
                        && (inner.retained_links.contains_key(&key)
                            || inner.retained_links.len() < sync::MAX_CHECKPOINT_LINKS)
                    {
                        inner.retained_links.insert(key, op.clone());
                    }
                }
            }
            Body::Rotate(bundle) => {
                let id = op.signer();
                if after
                    .state()
                    .members
                    .get(&id)
                    .is_some_and(|m| m.rotated == op.unsigned().seq && m.bundle == *bundle)
                    && (inner.retained_rotations.contains_key(&id)
                        || inner.retained_rotations.len() < sync::MAX_CHECKPOINT_ROTATIONS)
                {
                    inner.retained_rotations.insert(id, op.clone());
                }
            }
            _ => {}
        }
    }
    gc_retained(inner, after, me);
}

/// Drops retained admission, link, and rotation proofs no longer matching live
/// state, and retained removal proofs that every live computer member and
/// plain host has acknowledged.
pub(super) fn gc_retained(inner: &mut Inner, log: &Log, me: MemberId) {
    let state = log.state();
    inner
        .retained_admissions
        .retain(|id, _| state.members.get(id).is_some_and(|member| member.seq == 0));
    inner.retained_links.retain(|(phone, host), op| {
        matches!(
            op.body(),
            Body::Link(link)
                if link.host == *host
                    && state.links.get(&(*phone, *host)) == Some(&link.device_key)
        )
    });
    inner.retained_rotations.retain(|id, op| {
        matches!(
            op.body(),
            Body::Rotate(bundle)
                if state
                    .members
                    .get(id)
                    .is_some_and(|m| m.rotated == op.unsigned().seq && m.bundle == *bundle)
        )
    });
    let live_members: Vec<Holder> = state
        .members
        .iter()
        .filter(|(id, member)| **id != me && member.bundle.host.is_some())
        .map(|(id, _)| Holder::Member(*id))
        .collect();
    let plain_hosts: Vec<_> = state
        .hosts
        .iter()
        .filter(|(_, host)| host.intro.kind == HostKind::Agent)
        .map(|(id, _)| *id)
        .collect();
    inner.retained_removals.retain(|id, retained| {
        let member_needs = live_members
            .iter()
            .any(|holder| inner.held.get(holder).is_none_or(|held| !held.contains(id)));
        if member_needs {
            return true;
        }
        if retained.op.signer() != me || !access::for_agents(state, &retained.op) {
            return false;
        }
        plain_hosts.iter().any(|host| {
            let holder = Holder::Host(*host);
            let missing_op = inner
                .held
                .get(&holder)
                .is_none_or(|held| !held.contains(id));
            let missing_also = !retained.also.is_empty()
                && retained.also.iter().any(|member| {
                    !inner
                        .held_also
                        .get(host)
                        .and_then(|kept| kept.get(id))
                        .is_some_and(|kept| kept.contains(member))
                });
            missing_op || missing_also
        })
    });
}

/// Verified retained `Body::Admit`, `Body::Link`, and `Body::Rotate`
/// operations to attach when sending a pruned checkpoint snapshot.
pub(super) fn encoded_proofs(inner: &Inner, log: &Log) -> (Vec<String>, Vec<String>, Vec<String>) {
    let state = log.state();
    let admissions: Vec<&Op> = inner
        .retained_admissions
        .iter()
        .filter(|(id, _)| state.members.get(*id).is_some_and(|m| m.seq == 0))
        .take(sync::MAX_CHECKPOINT_ADMISSIONS)
        .map(|(_, op)| op)
        .collect();
    let links: Vec<&Op> = inner
        .retained_links
        .iter()
        .filter(|((phone, host), op)| {
            matches!(
                op.body(),
                Body::Link(link)
                    if link.host == *host
                        && state.links.get(&(*phone, *host)) == Some(&link.device_key)
            )
        })
        .take(sync::MAX_CHECKPOINT_LINKS)
        .map(|(_, op)| op)
        .collect();
    let rotations: Vec<&Op> = inner
        .retained_rotations
        .iter()
        .filter(|(id, op)| {
            matches!(
                op.body(),
                Body::Rotate(bundle)
                    if state
                        .members
                        .get(*id)
                        .is_some_and(|m| m.rotated == op.unsigned().seq && m.bundle == *bundle)
            )
        })
        .take(sync::MAX_CHECKPOINT_ROTATIONS)
        .map(|(_, op)| op)
        .collect();
    (
        sync::encode_ops(admissions),
        sync::encode_ops(links),
        sync::encode_ops(rotations),
    )
}

/// Merges verified retained `Body::Admit`, `Body::Link`, and `Body::Rotate`
/// proofs carried alongside a checkpoint snapshot into `inner`.
pub(super) fn merge_proofs(
    inner: &mut Inner,
    log: &Log,
    admissions: Vec<Op>,
    links: Vec<Op>,
    rotations: Vec<Op>,
) {
    let state = log.state();
    let fleet = log.fleet();
    for op in admissions {
        let Body::Admit(admit) = op.body() else {
            continue;
        };
        let id = admit.bundle.id();
        if state.members.get(&id).is_some_and(|m| m.seq == 0)
            && sync::admits_with_evidence(log, &id, std::slice::from_ref(&op))
            && (inner.retained_admissions.contains_key(&id)
                || inner.retained_admissions.len() < sync::MAX_CHECKPOINT_ADMISSIONS)
        {
            inner.retained_admissions.entry(id).or_insert(op);
        }
    }
    for op in links {
        let Body::Link(link) = op.body() else {
            continue;
        };
        let key = (op.signer(), link.host);
        if op.unsigned().fleet != fleet || state.links.get(&key) != Some(&link.device_key) {
            continue;
        }
        let Some(phone) = state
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
            .is_ok()
            && (inner.retained_links.contains_key(&key)
                || inner.retained_links.len() < sync::MAX_CHECKPOINT_LINKS)
        {
            inner.retained_links.insert(key, op);
        }
    }
    for op in rotations {
        let Body::Rotate(bundle) = op.body() else {
            continue;
        };
        let id = op.signer();
        if op.unsigned().fleet != fleet {
            continue;
        }
        let Some(member) = state
            .members
            .get(&id)
            .filter(|m| m.rotated == op.unsigned().seq && m.bundle == *bundle)
        else {
            continue;
        };
        if member
            .bundle
            .verifying_key()
            .and_then(|vk| op.verify(&vk))
            .is_ok()
            && (inner.retained_rotations.contains_key(&id)
                || inner.retained_rotations.len() < sync::MAX_CHECKPOINT_ROTATIONS)
        {
            inner.retained_rotations.insert(id, op);
        }
    }
}

/// Re-signs one of this computer's own unseen operations onto `draft` after
/// adopting a peer's checkpoint, skipping operations already superseded by
/// `draft`'s state or concurrent allows targeting a pair denied in the adopted
/// checkpoint (so deny always beats concurrent allow).
fn rebase_own_op(
    draft: &mut Log,
    body: &Body,
    denied_in_checkpoint: &BTreeSet<(HostId, MemberId)>,
    me: MemberId,
    key: &SigningKey,
    now_ms: u64,
    last_seq: &mut u64,
) -> Result<()> {
    let state = draft.state();
    let skip = match body {
        Body::Checkpoint(_) => true,
        Body::HostRemove(host) => !state.hosts.contains_key(host),
        Body::Admit(admit) => {
            let id = admit.bundle.id();
            state.members.contains_key(&id) || state.tombstones.contains(&id)
        }
        Body::Remove(remove) => remove.targets().all(|t| state.tombstones.contains(t)),
        Body::HostSeen(seen) => state
            .hosts
            .get(&seen.record.host)
            .is_none_or(|host| host.record.rev >= seen.record.rev),
        Body::HostAdd(intro) => intro
            .id()
            .ok()
            .is_some_and(|id| state.hosts.contains_key(&id)),
        Body::Access(access) => {
            if !state.hosts.contains_key(&access.host)
                || !state.members.contains_key(&access.member)
            {
                true
            } else if access.allow {
                denied_in_checkpoint.contains(&(access.host, access.member))
                    || state
                        .access
                        .get(&(access.host, access.member))
                        .is_none_or(|reg| reg.allow)
            } else {
                state
                    .access
                    .get(&(access.host, access.member))
                    .is_some_and(|reg| !reg.allow)
            }
        }
        Body::Link(link) => !state.hosts.contains_key(&link.host),
        Body::Found(_) => true,
        Body::Rotate(_) => false,
    };
    if skip {
        return Ok(());
    }
    let op = draft_with_floor(draft, me, now_ms, body.clone(), *last_seq).sign(key)?;
    match draft.insert(op.clone(), now_ms)? {
        Inserted::Applied | Inserted::Known => {}
        Inserted::Pending => return Err(Error::NotApplied),
    }
    *last_seq = (*last_seq).max(op.unsigned().seq);
    Ok(())
}

/// Highest sequence number `me` has used in `log`, across both `state` and `ops`.
fn highest_seq(log: &Log, me: MemberId) -> u64 {
    let from_state = log.state().members.get(&me).map_or(0, |member| member.seq);
    let from_ops = log
        .ops()
        .filter(|op| op.signer() == me)
        .map(|op| op.unsigned().seq)
        .max()
        .unwrap_or(0);
    from_state.max(from_ops)
}

impl Fleet {
    /// Encoded retained `Body::Admit`, `Body::Link`, and `Body::Rotate` proofs
    /// to attach alongside a pruned checkpoint snapshot.
    pub(crate) fn retained_proofs_encoded(
        &self,
        inner: &Inner,
        log: &Log,
    ) -> (Vec<String>, Vec<String>, Vec<String>) {
        encoded_proofs(inner, log)
    }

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
        let kept_removals = inner.retained_removals.clone();
        let kept_admissions = inner.retained_admissions.clone();
        let kept_links = inner.retained_links.clone();
        let kept_rotations = inner.retained_rotations.clone();
        let kept_log = inner.log.replace(draft);
        let kept_seq = std::mem::replace(&mut inner.last_seq, next_seq);
        if let (Some(before), Some(after)) = (kept_log.as_ref(), inner.log.as_ref()) {
            let after_clone = after.clone();
            retain_before_prune(&mut inner, before, &after_clone, self.me);
        }
        if let Err(error) = self.save(&inner) {
            inner.log = kept_log;
            inner.last_seq = kept_seq;
            inner.retained_removals = kept_removals;
            inner.retained_admissions = kept_admissions;
            inner.retained_links = kept_links;
            inner.retained_rotations = kept_rotations;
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
        // While unacknowledged removals are still in-log and the log is not
        // critically close to capacity, let `removals::flood` deliver them with
        // full history first; once critically full (or on demand), pruning
        // still retains the removal proofs in `retained_removals`.
        if log.counted_ops().0 < MAX_OPS - 64 && removals::has_owed_in_log(inner, log, self.me) {
            return false;
        }
        let before = log.clone();
        let mut draft = log.clone();
        let mut next_seq = inner.last_seq.max(highest_seq(&draft, self.me));
        match checkpoint_log(&mut draft, self.me, &self.key, now_ms, &mut next_seq) {
            Ok(true) => {
                retain_before_prune(inner, &before, &draft, self.me);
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
    ///
    /// Refuses checkpoints signed by suspended members or that would drop any
    /// other live member's verified operations (`Rotate`, `Access`,
    /// `HostRemove`, `HostAdd`, `Link`, `Admit`, `Remove`). If only this
    /// computer (`self.me`) has unseen operations in `log.ops()`, atomically
    /// re-signs them onto the adopted checkpoint so no local change or access
    /// denial is ever lost. Returns `1` if refused, `0` otherwise.
    pub(super) fn apply_incoming_checkpoint(
        &self,
        inner: &mut Inner,
        checkpoint: Option<sync::DecodedCheckpoint>,
        now_ms: u64,
    ) -> usize {
        let Some(sync::DecodedCheckpoint {
            op: cp,
            state,
            admissions,
            links,
            rotations,
        }) = checkpoint
        else {
            return 0;
        };
        let Some(log) = inner.log.as_ref() else {
            return 0;
        };
        if suspensions::suspended(inner, log, now_ms).contains(&cp.signer()) {
            return 1;
        }
        // If we already hold this checkpoint in our DAG, prune locally if
        // possible without touching concurrent operations.
        if log.root().is_some_and(|root| root.id() == cp.id()) {
            let log_clone = log.clone();
            merge_proofs(inner, &log_clone, admissions, links, rotations);
            return 0;
        }
        if log.get(&cp.id()).is_some() {
            let before = log.clone();
            let mut draft = log.clone();
            if draft.prune(&cp.id()).is_ok() {
                retain_before_prune(inner, &before, &draft, self.me);
                merge_proofs(inner, &draft, admissions, links, rotations);
                inner.log = Some(draft);
            }
            return 0;
        }
        let our_seq = highest_seq(log, self.me);
        let plan = match log.plan_checkpoint_adoption(
            cp,
            &state,
            &links,
            &rotations,
            Some(self.me),
            now_ms,
        ) {
            Ok(Some(plan)) => plan,
            Ok(None) => return 0,
            Err(_) => return 1,
        };
        let (mut next, own_ops) = plan;
        let denied_in_checkpoint: BTreeSet<(HostId, MemberId)> = next
            .state()
            .access
            .iter()
            .filter(|(_, reg)| !reg.allow)
            .map(|(pair, _)| *pair)
            .collect();
        let mut next_seq = inner.last_seq.max(our_seq);
        for op in &own_ops {
            if rebase_own_op(
                &mut next,
                op.body(),
                &denied_in_checkpoint,
                self.me,
                &self.key,
                now_ms,
                &mut next_seq,
            )
            .is_err()
            {
                return 1;
            }
        }
        let before = log.clone();
        retain_before_prune(inner, &before, &next, self.me);
        merge_proofs(inner, &next, admissions, links, rotations);
        inner.last_seq = next_seq;
        inner.log = Some(next);
        0
    }
}
