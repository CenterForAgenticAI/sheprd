//! The log carried between daemons inside the relay tunnel, around an
//! anchor (`docs/fleet-v2-plan.md`, Phase 1; `control::fleet::exchange`
//! for the wire), so every change reaches every computer member while
//! Sheprd is closed, in about two hops.
//!
//! Every daemon ranks the live computer members the same way
//! ([`exchange::rank`]) and takes as its anchor the first one it is not
//! backing off from. A member that is not the anchor syncs with it when its
//! log moves, and every [`REFRESH`] or so; the anchor syncs with every
//! member it has not synced since its log moved. A member that takes a
//! change from a peer other than its own anchor, which ranks it as anchor,
//! passes it on as an anchor would for a while, so views that differ never
//! strand a change. Removals do not wait for any of this: they travel on
//! their own (`removals`).

use super::{Fleet, Holder, removals::Backoff};
use crate::control::fleet::{
    FleetId, Log, MemberId, Op, OpId,
    exchange::{self, MAX_BATCHES, MAX_CHECKPOINT_FRAME, Message, PURPOSE_SYNC},
    removal::{CONCURRENT, SESSION},
    sync,
};
use crate::desktop::record::Record;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::Semaphore,
};

/// How often a member syncs with its anchor when nothing moved, before
/// up to a quarter more: what brings a change missed while away, and
/// notices an anchor that went.
pub(crate) const REFRESH: Duration = Duration::from_secs(600);
/// How often the plan is looked at again while nothing moves.
const TICK: Duration = Duration::from_secs(15);

/// What the sync's two halves share: the dialing loop and the sessions
/// other members dial in for.
#[derive(Debug)]
pub(crate) struct Peers {
    /// Sessions other members dialed in for, at most [`CONCURRENT`].
    inbound: Semaphore,
    shared: Mutex<Shared>,
}

#[derive(Debug, Default)]
struct Shared {
    /// This computer's digest when it last synced each member, either
    /// way: a member is owed a sync once it moves.
    synced: BTreeMap<MemberId, [u8; 32]>,
    /// When each member last synced over the tunnel, either way.
    tunneled: BTreeMap<MemberId, Instant>,
    /// The anchor the loop chose last.
    anchor: Option<MemberId>,
    /// Until when this computer passes changes on as an anchor does,
    /// since a member that ranks it as anchor handed it one.
    serving_until: Option<Instant>,
}

impl Default for Peers {
    fn default() -> Self {
        Self {
            inbound: Semaphore::new(CONCURRENT),
            shared: Mutex::default(),
        }
    }
}

impl Peers {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The members synced over the tunnel within `within`: Sheprd leaves
    /// those to the daemon rather than syncing them over SSH as well.
    pub(crate) fn tunneled(&self, within: Duration) -> Vec<MemberId> {
        let now = Instant::now();
        self.shared()
            .tunneled
            .iter()
            .filter(|(_, at)| now.duration_since(**at) < within)
            .map(|(member, _)| *member)
            .collect()
    }

    fn synced(&self, member: MemberId, digest: [u8; 32]) {
        let mut shared = self.shared();
        shared.synced.insert(member, digest);
        shared.tunneled.insert(member, Instant::now());
    }
}

/// What the loop reads of the fleet each time: the members it may sync
/// and how to dial them, and where this log stands.
struct Plan {
    fleet: FleetId,
    digest: [u8; 32],
    peers: BTreeMap<MemberId, Record>,
}

fn plan(fleet: &Fleet) -> Option<Plan> {
    let suspended: BTreeSet<MemberId> = fleet.suspended().into_iter().collect();
    let inner = fleet.inner();
    let log = inner.log.as_ref()?;
    let state = log.state();
    // Only a member syncs others: a computer holding the log as a shared
    // host has no fleet key the others take.
    if !state.members.contains_key(&fleet.me()) {
        return None;
    }
    let peers = state
        .members
        .iter()
        .filter(|(id, _)| **id != fleet.me() && !suspended.contains(id))
        .filter_map(|(id, member)| {
            let host = member.bundle.host.as_ref()?.id().ok()?;
            let record = super::removals::record(state, &host, &member.bundle.name)?;
            Some((*id, record))
        })
        .collect();
    Some(Plan {
        fleet: log.fleet(),
        digest: exchange::digest(log.heads()),
        peers,
    })
}

/// Whom this computer syncs now, given `plan`, what it last synced, the
/// peers it can `reach` (it is not backing off from them) and those `idle`
/// (no session with them runs), and whether its anchor refresh is due; and
/// its anchor. The anchor is chosen by reach alone: a healthy anchor in a
/// slow session stays the anchor.
fn targets(
    me: MemberId,
    plan: &Plan,
    shared: &Shared,
    reach: impl Fn(&MemberId) -> bool,
    idle: impl Fn(&MemberId) -> bool,
    refresh: bool,
    now: Instant,
) -> (Option<MemberId>, Vec<MemberId>) {
    let ranked = exchange::rank(plan.fleet, plan.peers.keys().copied().chain([me]));
    let available = |member: &MemberId| reach(member) && idle(member);
    let anchor = ranked
        .iter()
        .copied()
        .find(|member| *member == me || reach(member));
    let owed = |member: &MemberId| shared.synced.get(member) != Some(&plan.digest);
    let serving = anchor == Some(me) || shared.serving_until.is_some_and(|until| until > now);
    let targets = if serving {
        ranked
            .into_iter()
            .filter(|member| *member != me && owed(member) && available(member))
            .collect()
    } else {
        anchor
            .filter(|anchor| *anchor != me && (refresh || owed(anchor)) && available(anchor))
            .into_iter()
            .collect()
    };
    (anchor, targets)
}

/// Keeps every computer member's log current, for the life of the daemon.
pub(crate) async fn run(fleet: Arc<Fleet>) {
    let mut changed = fleet.watch();
    let mut backoff = Backoff::default();
    let outbound = Arc::new(Semaphore::new(CONCURRENT));
    let (done_send, mut done) = tokio::sync::mpsc::channel::<(MemberId, bool)>(64);
    let mut busy = BTreeSet::new();
    let mut tick = tokio::time::interval(TICK);
    let refresh = REFRESH.mul_f64(1.0 + f64::from(random_byte()) / 1020.0);
    let mut refreshed: Option<Instant> = None;
    loop {
        tokio::select! {
            result = changed.changed() => if result.is_err() { return },
            _ = tick.tick() => {}
            Some((peer, ok)) = done.recv() => {
                busy.remove(&peer);
                if ok {
                    backoff.done(&Holder::Member(peer));
                    if fleet.peers.shared().anchor == Some(peer) {
                        refreshed = Some(Instant::now());
                    }
                } else {
                    backoff.failed(Holder::Member(peer), Instant::now());
                }
            }
        }
        let read = fleet.clone();
        let Ok(Some(plan)) = tokio::task::spawn_blocking(move || plan(&read)).await else {
            continue;
        };
        let now = Instant::now();
        let reach = |member: &MemberId| backoff.due(&Holder::Member(*member), now);
        let idle = |member: &MemberId| !busy.contains(member);
        let due = refreshed.is_none_or(|at| now.duration_since(at) >= refresh);
        let targets = {
            let mut shared = fleet.peers.shared();
            let (anchor, targets) = targets(fleet.me(), &plan, &shared, reach, idle, due, now);
            if shared.anchor != anchor {
                tracing::debug!(anchor = ?anchor.map(|anchor| anchor.short()), "the fleet's anchor here changed");
                shared.anchor = anchor;
            }
            targets
        };
        for peer in targets {
            let Some(record) = plan.peers.get(&peer).cloned() else {
                continue;
            };
            let Ok(permit) = outbound.clone().try_acquire_owned() else {
                break;
            };
            busy.insert(peer);
            let (fleet, done, serving) = (fleet.clone(), done_send.clone(), plan.fleet);
            tokio::spawn(async move {
                let ok = tokio::time::timeout(SESSION, dial(&fleet, serving, peer, &record))
                    .await
                    .is_ok_and(|ok| ok);
                drop(permit);
                let _ = done.send((peer, ok)).await;
            });
        }
    }
}

fn random_byte() -> u8 {
    let mut byte = [0];
    let _ = getrandom::fill(&mut byte);
    byte[0]
}

/// One sync with `peer`, dialed: whether it ended with both sides holding
/// what the other had.
async fn dial(fleet: &Arc<Fleet>, serving: FleetId, peer: MemberId, record: &Record) -> bool {
    let state_dir = fleet.state_dir().to_owned();
    let Ok(Ok(keys)) =
        tokio::task::spawn_blocking(move || crate::desktop::keys::Keys::load_or_create(&state_dir))
            .await
    else {
        return false;
    };
    let Ok((connection, mut tunnel)) = crate::desktop::connect::open_record(record, &keys).await
    else {
        return false;
    };
    let mut opening = vec![PURPOSE_SYNC];
    opening.extend_from_slice(&crate::control::fleet::removal::prove(
        fleet.key(),
        &tunnel.hash,
    ));
    let io = &mut tunnel.io;
    if io.write_all(&opening).await.is_err() {
        return false;
    }
    let Some(hello) = with_log(fleet, serving, exchange::hello) else {
        return false;
    };
    if write(io, &hello).await.is_err() {
        return false;
    }
    let theirs = match read(io).await {
        // Already alike: it holds what it says, which this side's `Hello`
        // named.
        Ok(Message::Done { digest }) => {
            fleet.peers.synced(peer, digest);
            drop(connection);
            return true;
        }
        Ok(Message::Hello { locators, .. }) => locators,
        _ => return false,
    };
    if !take(fleet, serving, io).await {
        return false;
    }
    let Some(frames) = frames_for(fleet, serving, &theirs) else {
        return false;
    };
    for frame in &frames {
        if write(io, frame).await.is_err() {
            return false;
        }
    }
    let Ok(Message::Done { digest: theirs }) = read(io).await else {
        return false;
    };
    // What the peer says it holds, not what this side holds now: a change
    // made here since the frames were built stays owed to it.
    fleet.peers.synced(peer, theirs);
    // And what this side holds, for the peer to keep the same way.
    let Some(mine) = with_log(fleet, serving, |log| exchange::digest(log.heads())) else {
        return false;
    };
    let _ = write(io, &Message::Done { digest: mine }).await;
    drop(connection);
    true
}

/// Serves one sync `member` dialed in for, after its proof.
pub(crate) async fn serve(
    fleet: Arc<Fleet>,
    member: MemberId,
    io: &mut (impl AsyncRead + AsyncWrite + Unpin),
) {
    let Ok(_permit) = fleet.peers.inbound.try_acquire() else {
        return;
    };
    if tokio::time::timeout(SESSION, answer(&fleet, member, io))
        .await
        .is_err()
    {
        tracing::debug!("a fleet sync timed out");
    }
}

async fn answer(
    fleet: &Arc<Fleet>,
    member: MemberId,
    io: &mut (impl AsyncRead + AsyncWrite + Unpin),
) {
    // The fleet this session serves: what it takes goes into that one
    // only, never into a fleet joined since, or none after a scrub.
    let Some(serving) = fleet.inner().log.as_ref().map(Log::fleet) else {
        return;
    };
    let Ok(Message::Hello { digest, locators }) = read(io).await else {
        return;
    };
    let Some((mine, hello)) = with_log(fleet, serving, |log| {
        (exchange::digest(log.heads()), exchange::hello(log))
    }) else {
        return;
    };
    let Some(frames) = frames_for(fleet, serving, &locators) else {
        return;
    };
    if digest == mine {
        if write(io, &Message::Done { digest: mine }).await.is_ok() {
            fleet.peers.synced(member, mine);
        }
        return;
    }
    if write(io, &hello).await.is_err() {
        return;
    }
    for frame in &frames {
        if write(io, frame).await.is_err() {
            return;
        }
    }
    if !take(fleet, serving, io).await {
        return;
    }
    let Some(now) = with_log(fleet, serving, |log| exchange::digest(log.heads())) else {
        return;
    };
    if write(io, &Message::Done { digest: now }).await.is_err() {
        return;
    }
    // What the dialer says it holds once it took this side's frames; a
    // dialer that does not say leaves itself owed.
    if let Ok(Message::Done { digest: theirs }) = read(io).await {
        fleet.peers.synced(member, theirs);
    }
    if now != mine {
        let mut shared = fleet.peers.shared();
        // Handed a change by a member that ranks this one as anchor: pass
        // it on as the anchor would.
        if shared.anchor != Some(member) {
            shared.serving_until = Some(Instant::now() + REFRESH);
        }
    }
}

/// What a side whose locators are `locators` lacks from the log of
/// `serving`: the snapshot it was pruned to first when they do not reach
/// it, with the proofs `fleet apply` sends beside one, then `Ops` frames.
fn frames_for(fleet: &Fleet, serving: FleetId, locators: &[OpId]) -> Option<Vec<Message>> {
    let inner = fleet.inner();
    let log = inner.log.as_ref().filter(|log| log.fleet() == serving)?;
    let mut frames = Vec::new();
    if log.needs_checkpoint_for(locators)
        && let Ok(Some((checkpoint, _))) = sync::Checkpoint::encode_from_log(log)
    {
        let checkpoint =
            checkpoint.with_admissions(super::checkpoint::encoded_admissions(&inner, log));
        if let Ok(json) = serde_json::to_vec(&checkpoint) {
            frames.push(Message::Checkpoint(json));
        }
    }
    frames.extend(exchange::batches(log, locators));
    Some(frames)
}

/// Reads a `Checkpoint`, when one comes, and `Ops` frames up to the last
/// one, taking each into `serving` as it arrives, so what is held at once
/// is one frame however long the log: whether they all arrived and were
/// kept.
async fn take(fleet: &Arc<Fleet>, serving: FleetId, io: &mut (impl AsyncRead + Unpin)) -> bool {
    let mut checkpoint = None;
    for round in 0..=MAX_BATCHES {
        let (batch, last) = match read(io).await {
            Ok(Message::Ops { ops, last }) => (ops, last),
            Ok(Message::Checkpoint(json)) if round == 0 => {
                let Ok(decoded) = serde_json::from_slice::<sync::Checkpoint>(&json)
                    .map_err(|_| crate::control::fleet::Error::Encoding)
                    .and_then(|checkpoint| checkpoint.decode_full())
                else {
                    return false;
                };
                checkpoint = Some(decoded);
                continue;
            }
            _ => return false,
        };
        let Ok(ops) = batch
            .iter()
            .map(|op| Op::decode(op))
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        // The checkpoint goes with the first frame after it.
        let checkpoint = checkpoint.take();
        if !ops.is_empty() || checkpoint.is_some() {
            let taking = fleet.clone();
            let kept = tokio::task::spawn_blocking(move || {
                taking
                    .receive_in(serving, checkpoint, ops, crate::web::now_ms())
                    .inspect_err(
                        |error| tracing::warn!(%error, "could not keep what another member synced"),
                    )
                    .is_ok()
            })
            .await
            .unwrap_or(false);
            if !kept {
                return false;
            }
        }
        if last {
            return true;
        }
    }
    false
}

/// `read` of the log, while it is still the fleet `serving`'s.
fn with_log<T>(fleet: &Fleet, serving: FleetId, read: impl FnOnce(&Log) -> T) -> Option<T> {
    let inner = fleet.inner();
    inner
        .log
        .as_ref()
        .filter(|log| log.fleet() == serving)
        .map(read)
}

async fn read(io: &mut (impl AsyncRead + Unpin)) -> crate::control::fleet::Result<Message> {
    let mut length = [0; 4];
    io.read_exact(&mut length)
        .await
        .map_err(|_| crate::control::fleet::Error::Encoding)?;
    let length = usize::try_from(u32::from_be_bytes(length))
        .map_err(|_| crate::control::fleet::Error::Bounds)?;
    if length > MAX_CHECKPOINT_FRAME {
        return Err(crate::control::fleet::Error::Bounds);
    }
    let mut bytes = vec![0; length];
    io.read_exact(&mut bytes)
        .await
        .map_err(|_| crate::control::fleet::Error::Encoding)?;
    Message::decode(&bytes)
}

async fn write(
    io: &mut (impl AsyncWrite + Unpin),
    message: &Message,
) -> crate::control::fleet::Result<()> {
    io.write_all(&message.frame()?)
        .await
        .map_err(|_| crate::control::fleet::Error::Encoding)?;
    io.flush()
        .await
        .map_err(|_| crate::control::fleet::Error::Encoding)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "spread/tests.rs"]
mod tests;
