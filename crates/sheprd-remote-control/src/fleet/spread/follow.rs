//! Sessions that stay open between a member and its anchor
//! (`docs/fleet-v2-plan.md`, Phase 2), so a change travels as it happens,
//! with no tunnel to dial for it, and the anchor knows who is connected.
//!
//! Either side sends `Hello` when the session opens and whenever its log
//! moves, with what the other lacks before it; a `Hello` that names less
//! than this side holds is answered with what it lacks. Every change
//! crosses each open session once, so members whose views of the anchor
//! differ still form a tree the change floods. The side dialed in to sends
//! the `Roster` of the members connected to it. A session that hears
//! nothing for [`SILENCE`] ends, and so does one whose peer is no longer
//! a live member here: removed or suspended, it is sent nothing more.
//!
//! Reading and writing run apart: the session only queues frames, and a
//! writer drains them with a deadline on each, so a side that stops
//! reading never stalls this one's reads. A write that misses its deadline,
//! or a queue that fills, ends the session.

use super::{Fleet, MemberId, checkpoint_for, decode_checkpoint, frames_for, with_log, write};
use crate::control::fleet::{
    FleetId, Op, OpId,
    exchange::{self, MAX_BATCHES, MAX_CHECKPOINT_FRAME, Message},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite},
    sync::mpsc,
};

/// How often a quiet session is pinged.
const PING: Duration = Duration::from_secs(20);
/// How long a session may stay silent before it ends.
pub(super) const SILENCE: Duration = Duration::from_secs(60);
/// How often a session's sides compare logs even when nothing moved.
const COMPARE: Duration = super::REFRESH;
/// Most sessions other members keep open to this one.
pub(super) const MAX_FOLLOWERS: usize = 1024;
/// Frames queued for the other side before the session gives up on it:
/// the whole log twice over, with room for `Hello`s and the like.
const OUTBOX: usize = 2 * MAX_BATCHES + 8;
/// Operations held as known to the other side between two of its `Hello`s.
const MAX_GIVEN: usize = 4 * crate::control::fleet::MAX_OPS;

static NEXT: AtomicU64 = AtomicU64::new(1);

/// One open session, as [`super::Shared::streams`] keeps it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stream {
    id: u64,
}

/// Keeps the session's place among the open ones while it runs.
struct Registered<'a> {
    fleet: &'a Fleet,
    peer: MemberId,
    id: u64,
}

impl Drop for Registered<'_> {
    fn drop(&mut self) {
        let mut shared = self.fleet.peers.shared();
        if shared
            .streams
            .get(&self.peer)
            .is_some_and(|stream| stream.id == self.id)
        {
            shared.streams.remove(&self.peer);
            if shared
                .roster
                .as_ref()
                .is_some_and(|(anchor, _)| *anchor == self.peer)
            {
                shared.roster = None;
            }
            drop(shared);
            self.fleet.peers.bump_roster();
        }
    }
}

/// Frames read as they arrive, so a read cut short by another branch
/// of `select!` loses nothing.
#[derive(Default)]
struct Frames {
    buffer: Vec<u8>,
}

impl Frames {
    async fn next(&mut self, io: &mut (impl AsyncRead + Unpin)) -> Option<Message> {
        loop {
            if let Some(message) = self.take() {
                return message;
            }
            let mut chunk = [0; 16 * 1024];
            match io.read(&mut chunk).await {
                Ok(0) | Err(_) => return None,
                Ok(read) => self.buffer.extend_from_slice(&chunk[..read]),
            }
        }
    }

    /// A whole frame from the buffer: `None` until one arrived,
    /// `Some(None)` for one that does not read.
    fn take(&mut self) -> Option<Option<Message>> {
        let length: [u8; 4] = self.buffer.get(..4)?.try_into().ok()?;
        let length = usize::try_from(u32::from_be_bytes(length)).unwrap_or(usize::MAX);
        if length > MAX_CHECKPOINT_FRAME {
            return Some(None);
        }
        let bytes = self.buffer.get(4..4 + length)?;
        let message = Message::decode(bytes).ok();
        self.buffer.drain(..4 + length);
        Some(message)
    }
}

/// Runs a session with `peer` until either side ends it or it falls
/// silent: `outbound` when this computer dialed it. Whether it got as far
/// as the other side's first `Hello`, which tells a peer that follows from
/// one that ended the session at once.
pub(super) async fn run(
    fleet: &Arc<Fleet>,
    serving: FleetId,
    peer: MemberId,
    outbound: bool,
    io: &mut (impl AsyncRead + AsyncWrite + Unpin),
) -> bool {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let replaced = fleet.peers.shared().streams.insert(peer, Stream { id });
    if replaced.is_none() {
        fleet.peers.bump_roster();
    }
    let _registered = Registered { fleet, peer, id };
    let (mut reader, mut writer) = tokio::io::split(io);
    let (outbox, queued) = mpsc::channel(OUTBOX);
    let outbox = Outbox(outbox);
    let mut followed = false;
    tokio::select! {
        () = drain(queued, &mut writer) => {}
        () = session(fleet, serving, peer, outbound, &mut reader, &outbox, &mut followed) => {}
    }
    followed
}

/// The session's reads and what they and local changes queue, until either
/// side ends it or it falls silent. `followed` is set at the other side's
/// first `Hello`.
async fn session(
    fleet: &Arc<Fleet>,
    serving: FleetId,
    peer: MemberId,
    outbound: bool,
    reader: &mut (impl AsyncRead + Unpin),
    outbox: &Outbox,
    followed: &mut bool,
) {
    let mut changed = fleet.watch();
    let mut roster = fleet.peers.roster.subscribe();
    let mut frames = Frames::default();
    let mut ping = tokio::time::interval(PING);
    let mut compare = tokio::time::interval(COMPARE);
    compare.reset();
    let mut heard = Instant::now();
    // What the other side holds: its locators, and what crossed since.
    let mut theirs: Option<Vec<OpId>> = None;
    let mut given: Vec<OpId> = Vec::new();
    let mut said: Option<[u8; 32]> = None;
    if !hello(fleet, serving, outbox, &mut said) {
        return;
    }
    if !outbound && !send_roster(fleet, outbox) {
        return;
    }
    loop {
        tokio::select! {
            message = frames.next(reader) => {
                let Some(message) = message else { break };
                if !still_member(fleet, serving, peer) {
                    break;
                }
                heard = Instant::now();
                let ok = match message {
                    Message::Hello { digest, locators } => {
                        given.clear();
                        *followed = true;
                        let ok = answer(fleet, serving, peer, outbox, digest, &locators, &mut said);
                        theirs = Some(locators);
                        ok
                    }
                    Message::Ops { ops, .. } => take(fleet, serving, ops, &mut given).await,
                    Message::Checkpoint(json) => adopt(fleet, serving, json).await,
                    Message::Ping => outbox.queue(Message::Pong),
                    Message::Roster(members) => {
                        if outbound {
                            fleet.peers.shared().roster = Some((peer, members));
                        }
                        true
                    }
                    Message::Pong | Message::Done { .. } => true,
                };
                if !ok {
                    break;
                }
            }
            result = changed.changed() => {
                // A change may be the peer's removal: checked before
                // anything more is queued for it.
                if result.is_err() || !still_member(fleet, serving, peer) {
                    break;
                }
                if let Some(theirs) = &theirs
                    && !give(fleet, serving, outbox, theirs, &mut given)
                {
                    break;
                }
                if !hello(fleet, serving, outbox, &mut said) {
                    break;
                }
            }
            result = roster.changed(), if !outbound => {
                if result.is_err()
                    || !still_member(fleet, serving, peer)
                    || !send_roster(fleet, outbox)
                {
                    break;
                }
            }
            _ = compare.tick() => {
                said = None;
                if !still_member(fleet, serving, peer) || !hello(fleet, serving, outbox, &mut said) {
                    break;
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE
                    || !still_member(fleet, serving, peer)
                    || !outbox.queue(Message::Ping)
                {
                    break;
                }
            }
        }
    }
}

/// Whether `peer` is still a member of the fleet `serving` here and not
/// suspended: the proof that opened the session holds only while it is.
fn still_member(fleet: &Fleet, serving: FleetId, peer: MemberId) -> bool {
    with_log(fleet, serving, |log| {
        log.state().members.contains_key(&peer)
    }) == Some(true)
        && !fleet.suspended().contains(&peer)
}

/// Frames queued for the other side, which [`drain`] writes.
struct Outbox(mpsc::Sender<Message>);

impl Outbox {
    /// Queues `frame`: false once the other side has fallen [`OUTBOX`]
    /// frames behind, which ends the session.
    fn queue(&self, frame: Message) -> bool {
        self.0.try_send(frame).is_ok()
    }
}

/// Writes queued frames in order until one fails or misses its
/// [`SILENCE`] deadline.
async fn drain(mut queued: mpsc::Receiver<Message>, writer: &mut (impl AsyncWrite + Unpin)) {
    while let Some(frame) = queued.recv().await {
        match tokio::time::timeout(SILENCE, write(writer, &frame)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) | Err(_) => return,
        }
    }
}

/// Sends this side's `Hello` unless the last one said the same.
fn hello(fleet: &Fleet, serving: FleetId, outbox: &Outbox, said: &mut Option<[u8; 32]>) -> bool {
    let Some(hello) = with_log(fleet, serving, exchange::hello) else {
        return false;
    };
    let Message::Hello { digest, .. } = &hello else {
        return false;
    };
    if *said == Some(*digest) {
        return true;
    }
    *said = Some(*digest);
    outbox.queue(hello)
}

/// Answers the other side's `Hello` with what it lacks, and with this
/// side's own `Hello` when the logs differ and it has not said it yet.
fn answer(
    fleet: &Fleet,
    serving: FleetId,
    peer: MemberId,
    outbox: &Outbox,
    digest: [u8; 32],
    locators: &[OpId],
    said: &mut Option<[u8; 32]>,
) -> bool {
    let Some(mine) = with_log(fleet, serving, |log| exchange::digest(log.heads())) else {
        return false;
    };
    if digest == mine {
        fleet.peers.synced(peer, mine);
        return true;
    }
    // A side behind the snapshot this log was pruned to gets it first.
    let Some(frames) = frames_for(fleet, serving, locators) else {
        return false;
    };
    if !send(outbox, frames) {
        return false;
    }
    hello(fleet, serving, outbox, said)
}

/// Sends what the other side lacks since `theirs` and `given`, which it
/// then holds as given.
fn give(
    fleet: &Fleet,
    serving: FleetId,
    outbox: &Outbox,
    theirs: &[OpId],
    given: &mut Vec<OpId>,
) -> bool {
    let known: Vec<OpId> = theirs.iter().chain(given.iter()).copied().collect();
    let Some((frames, ids)) = ({
        let inner = fleet.inner();
        inner
            .log
            .as_ref()
            .filter(|log| log.fleet() == serving)
            .map(|log| {
                let ids: Vec<OpId> = log.missing_for(&known).into_iter().map(Op::id).collect();
                // A side behind the snapshot this log was pruned to since
                // gets it first.
                let mut frames: Vec<Message> =
                    checkpoint_for(&inner, log, &known).into_iter().collect();
                frames.extend(exchange::batches(log, &known));
                (frames, ids)
            })
    }) else {
        return false;
    };
    remember(given, ids);
    send(outbox, frames)
}

fn send(outbox: &Outbox, frames: Vec<Message>) -> bool {
    // Nothing to send is one empty last frame: leave it out.
    if let [Message::Ops { ops, .. }] = frames.as_slice()
        && ops.is_empty()
    {
        return true;
    }
    frames.into_iter().all(|frame| outbox.queue(frame))
}

/// Takes operations the other side sent, which it then holds as given.
async fn take(
    fleet: &Arc<Fleet>,
    serving: FleetId,
    ops: Vec<Vec<u8>>,
    given: &mut Vec<OpId>,
) -> bool {
    let Ok(ops) = ops
        .iter()
        .map(|op| Op::decode(op))
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    if ops.is_empty() {
        return true;
    }
    remember(given, ops.iter().map(Op::id).collect());
    let taking = fleet.clone();
    tokio::task::spawn_blocking(move || {
        taking
            .receive_in(serving, None, ops, crate::web::now_ms())
            .inspect_err(
                |error| tracing::warn!(%error, "could not keep what another member synced"),
            )
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

/// Takes the snapshot the other side's log was pruned to, which it sends
/// ahead of the operations when this side is behind it.
async fn adopt(fleet: &Arc<Fleet>, serving: FleetId, json: Vec<u8>) -> bool {
    let taking = fleet.clone();
    tokio::task::spawn_blocking(move || {
        let Some(checkpoint) = decode_checkpoint(&json) else {
            return false;
        };
        taking
            .receive_in(serving, Some(checkpoint), Vec::new(), crate::web::now_ms())
            .inspect_err(
                |error| tracing::warn!(%error, "could not keep the checkpoint another member sent"),
            )
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

fn remember(given: &mut Vec<OpId>, ids: Vec<OpId>) {
    given.extend(ids);
    if given.len() > MAX_GIVEN {
        let over = given.len() - MAX_GIVEN;
        given.drain(..over);
    }
}

fn send_roster(fleet: &Fleet, outbox: &Outbox) -> bool {
    let mut members = fleet.peers.connected(fleet.me());
    members.truncate(exchange::MAX_ROSTER);
    outbox.queue(Message::Roster(members))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "follow/tests.rs"]
mod tests;
