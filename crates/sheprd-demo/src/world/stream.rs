//! Stream channels and credit-bounded chunked delivery for the made-up core.

use sheprd_core_client::frame::{self, Kind};
use std::{
    collections::BTreeSet,
    sync::mpsc::{SyncSender, TrySendError},
};

/// Initial credit granted to each newly opened stream (matches `sheprd-core-client`).
pub(super) const INITIAL_CREDIT: i64 = 256 * 1024;
/// Upper bound on accumulated credit so arithmetic never overflows.
pub(super) const MAX_CREDIT: i64 = 8 << 20;
/// Maximum payload bytes sent in one chunked event/recovery frame so a line
/// larger than `INITIAL_CREDIT` streams cleanly as the client returns credit.
pub(super) const RECOVERY_CHUNK: usize = 32 * 1024;

/// Bytes queued for one connection's writer.
pub(crate) type Outbox = SyncSender<Vec<u8>>;

/// A stream a client opened: the events, or one terminal's screen.
pub(super) struct Sink {
    pub(super) conn: u64,
    pub(super) channel: u32,
    pub(super) out: Outbox,
    /// The terminal it shows; `None` for the event stream.
    pub(super) terminal: Option<String>,
    /// Remaining byte credit for this stream.
    pub(super) credit: i64,
    /// Terminal stream needs a fresh repaint once credit is replenished.
    pub(super) pending_repaint: bool,
    /// Terminals whose events were dropped while the outbox was full.
    pub(super) missed_terminals: BTreeSet<String>,
    /// Buffered JSON line being streamed in chunks across credit windows.
    pub(super) pending_notice: Vec<u8>,
    /// Next unsent byte offset inside `pending_notice`.
    pub(super) pending_offset: usize,
}

impl Sink {
    pub(super) fn new(conn: u64, channel: u32, out: Outbox, terminal: Option<String>) -> Self {
        Self {
            conn,
            channel,
            out,
            terminal,
            credit: INITIAL_CREDIT,
            pending_repaint: false,
            missed_terminals: BTreeSet::new(),
            pending_notice: Vec::new(),
            pending_offset: 0,
        }
    }

    pub(super) fn has_pending_notice(&self) -> bool {
        self.pending_offset < self.pending_notice.len()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FlushOutcome {
    Complete,
    Pending,
    Disconnected,
}

/// Streams as many chunks of `sink.pending_notice` as fit within remaining
/// credit and outbox capacity.
pub(super) fn flush_pending_notice(sink: &mut Sink) -> FlushOutcome {
    while sink.pending_offset < sink.pending_notice.len() {
        let Ok(avail) = usize::try_from(sink.credit) else {
            return FlushOutcome::Pending;
        };
        let len = (sink.pending_notice.len() - sink.pending_offset)
            .min(avail)
            .min(RECOVERY_CHUNK);
        if len == 0 {
            return FlushOutcome::Pending;
        }
        let chunk = &sink.pending_notice[sink.pending_offset..sink.pending_offset + len];
        match try_send(&sink.out, sink.channel, Kind::Data, chunk) {
            SendStatus::Sent => {
                sink.credit -= len as i64;
                sink.pending_offset += len;
            }
            SendStatus::Full => return FlushOutcome::Pending,
            SendStatus::Disconnected => return FlushOutcome::Disconnected,
        }
    }
    sink.pending_notice.clear();
    sink.pending_offset = 0;
    FlushOutcome::Complete
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SendStatus {
    Sent,
    Full,
    Disconnected,
}

pub(super) fn try_send(out: &Outbox, channel: u32, kind: Kind, payload: &[u8]) -> SendStatus {
    let Ok(frame) = frame::encode(channel, kind, payload) else {
        return SendStatus::Sent;
    };
    match out.try_send(frame) {
        Ok(()) => SendStatus::Sent,
        Err(TrySendError::Full(_)) => SendStatus::Full,
        Err(TrySendError::Disconnected(_)) => SendStatus::Disconnected,
    }
}

/// Queues a frame; false once the connection is gone.
pub(crate) fn send(out: &Outbox, channel: u32, kind: Kind, payload: &[u8]) -> bool {
    !matches!(
        try_send(out, channel, kind, payload),
        SendStatus::Disconnected
    )
}
