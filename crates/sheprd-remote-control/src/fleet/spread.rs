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
//!
//! A member also keeps a session open to its anchor ([`follow`]), which
//! carries each change as it happens both ways; while it is open, nothing
//! is dialed for that member. The anchor tells the members connected to it
//! who else is ([`Peers::online`]).

mod follow;

use super::{Fleet, Holder, removals::Backoff};
use crate::control::fleet::{
    FleetId, Log, MemberId, Op, OpId,
    exchange::{self, MAX_BATCHES, MAX_CHECKPOINT_FRAME, Message, PURPOSE_FOLLOW, PURPOSE_SYNC},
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
    /// Sessions other members keep open to this one.
    followers: Semaphore,
    /// Bumped when a session opens or ends, so the anchor tells the
    /// members connected to it.
    roster: tokio::sync::watch::Sender<u64>,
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
    /// The sessions open with other members, either way ([`follow`]).
    streams: BTreeMap<MemberId, follow::Stream>,
    /// The members connected to the anchor this computer follows, as it
    /// last said, by that anchor.
    roster: Option<(MemberId, Vec<MemberId>)>,
}

impl Default for Peers {
    fn default() -> Self {
        Self {
            inbound: Semaphore::new(CONCURRENT),
            followers: Semaphore::new(follow::MAX_FOLLOWERS),
            roster: tokio::sync::watch::Sender::new(0),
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

    /// This computer and the members it has a session open with.
    fn connected(&self, me: MemberId) -> Vec<MemberId> {
        let shared = self.shared();
        let mut members: Vec<MemberId> = shared.streams.keys().copied().collect();
        members.push(me);
        members.sort_unstable();
        members.dedup();
        members
    }

    /// The members online as this computer knows: itself, those it has a
    /// session open with, and those its anchor says are connected to it.
    pub(crate) fn online(&self, me: MemberId) -> Vec<MemberId> {
        let mut members = self.connected(me);
        if let Some((_, roster)) = &self.shared().roster {
            members.extend(roster.iter().copied());
        }
        members.sort_unstable();
        members.dedup();
        members
    }

    fn bump_roster(&self) {
        self.roster
            .send_modify(|count| *count = count.wrapping_add(1));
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
    // A member with a session open is kept current by it.
    let owed = |member: &MemberId| {
        !shared.streams.contains_key(member) && shared.synced.get(member) != Some(&plan.digest)
    };
    let serving = anchor == Some(me) || shared.serving_until.is_some_and(|until| until > now);
    let targets = if serving {
        ranked
            .into_iter()
            .filter(|member| *member != me && owed(member) && available(member))
            .collect()
    } else {
        anchor
            .filter(|anchor| {
                *anchor != me
                    && !shared.streams.contains_key(anchor)
                    && (refresh || owed(anchor))
                    && available(anchor)
            })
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
    // The session kept open to the anchor, and its own backoff: a peer on
    // an older build refuses it but still syncs when dialed.
    let mut following: Option<(MemberId, tokio::task::JoinHandle<()>)> = None;
    let mut follow_backoff = Backoff::default();
    let (followed_send, mut followed) = tokio::sync::mpsc::channel::<(MemberId, Followed)>(8);
    loop {
        tokio::select! {
            result = changed.changed() => if result.is_err() { return },
            _ = tick.tick() => {}
            Some((peer, outcome)) = followed.recv() => {
                if following.as_ref().is_some_and(|(followed, _)| *followed == peer) {
                    following = None;
                }
                let now = Instant::now();
                match outcome {
                    Followed::Ended => follow_backoff.done(&Holder::Member(peer)),
                    Followed::Refused => follow_backoff.failed(Holder::Member(peer), now),
                    Followed::Unreachable => {
                        follow_backoff.failed(Holder::Member(peer), now);
                        backoff.failed(Holder::Member(peer), now);
                    }
                }
            }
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
        let (anchor, targets) = {
            let mut shared = fleet.peers.shared();
            let (anchor, targets) = targets(fleet.me(), &plan, &shared, reach, idle, due, now);
            if shared.anchor != anchor {
                tracing::debug!(anchor = ?anchor.map(|anchor| anchor.short()), "the fleet's anchor here changed");
                shared.anchor = anchor;
            }
            (anchor, targets)
        };
        // Follow the anchor, and only it.
        let anchor = anchor.filter(|anchor| *anchor != fleet.me());
        if let Some((followed, task)) = &following
            && Some(*followed) != anchor
        {
            task.abort();
            following = None;
        }
        if following.is_none()
            && let Some(anchor) = anchor
            && follow_backoff.due(&Holder::Member(anchor), now)
            && let Some(record) = plan.peers.get(&anchor).cloned()
        {
            let (fleet, done, serving) = (fleet.clone(), followed_send.clone(), plan.fleet);
            let task = tokio::spawn(async move {
                let outcome = open_follow(&fleet, serving, anchor, &record).await;
                let _ = done.send((anchor, outcome)).await;
            });
            following = Some((anchor, task));
        }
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

/// How a session kept open to the anchor went.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Followed {
    /// The anchor was not reached: it may have gone.
    Unreachable,
    /// Reached, but it ended the session at once: an older build.
    Refused,
    /// It ran, then ended.
    Ended,
}

/// Dials `peer` and keeps a session open with it until either side ends it.
async fn open_follow(
    fleet: &Arc<Fleet>,
    serving: FleetId,
    peer: MemberId,
    record: &Record,
) -> Followed {
    let state_dir = fleet.state_dir().to_owned();
    let Ok(Ok(keys)) =
        tokio::task::spawn_blocking(move || crate::desktop::keys::Keys::load_or_create(&state_dir))
            .await
    else {
        return Followed::Unreachable;
    };
    let Ok(Ok((connection, mut tunnel))) =
        tokio::time::timeout(SESSION, crate::desktop::connect::open_record(record, &keys)).await
    else {
        return Followed::Unreachable;
    };
    let mut opening = vec![PURPOSE_FOLLOW];
    opening.extend_from_slice(&crate::control::fleet::removal::prove(
        fleet.key(),
        &tunnel.hash,
    ));
    if tunnel.io.write_all(&opening).await.is_err() {
        return Followed::Refused;
    }
    let ran = follow::run(fleet, serving, peer, true, &mut tunnel.io).await;
    drop(connection);
    if ran {
        Followed::Ended
    } else {
        Followed::Refused
    }
}

/// Keeps the session `member` dialed in to follow this computer open, after
/// its proof, until either side ends it.
pub(crate) async fn follow(
    fleet: Arc<Fleet>,
    member: MemberId,
    io: &mut (impl AsyncRead + AsyncWrite + Unpin),
) {
    let Ok(_permit) = fleet.peers.followers.try_acquire() else {
        return;
    };
    let Some(serving) = fleet.inner().log.as_ref().map(Log::fleet) else {
        return;
    };
    follow::run(&fleet, serving, member, false, io).await;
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
    let mut frames: Vec<Message> = checkpoint_for(&inner, log, locators).into_iter().collect();
    frames.extend(exchange::batches(log, locators));
    Some(frames)
}

/// The `Checkpoint` frame a side whose locators are `locators` needs
/// before any `Ops`: none while they reach this log's root.
fn checkpoint_for(inner: &super::Inner, log: &Log, locators: &[OpId]) -> Option<Message> {
    if !log.needs_checkpoint_for(locators) {
        return None;
    }
    let (checkpoint, _) = sync::Checkpoint::encode_from_log(log).ok()??;
    let checkpoint = checkpoint.with_admissions(super::checkpoint::encoded_admissions(inner, log));
    serde_json::to_vec(&checkpoint)
        .ok()
        .map(Message::Checkpoint)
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
                let Some(decoded) = decode_checkpoint(&json) else {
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

/// A `Checkpoint` frame's snapshot with its proofs, when it reads.
fn decode_checkpoint(json: &[u8]) -> Option<sync::DecodedCheckpoint> {
    serde_json::from_slice::<sync::Checkpoint>(json)
        .ok()?
        .decode_full()
        .ok()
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
