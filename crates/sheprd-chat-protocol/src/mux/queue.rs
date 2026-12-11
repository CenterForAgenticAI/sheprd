//! Priority-scheduled outbound frame queue for a multiplexed connection.
//!
//! Control frames (`Hello`, `Open`, `Credit`, `SetPriority`, and `Close` when
//! no data is pending for that stream) always dequeue ahead of data frames.
//! Among data frames, [`Priority::High`] streams preempt [`Priority::Background`]
//! streams up to [`HIGH_BURST`] consecutive frames so focused chats stay snappy
//! while background streams still make bounded progress under heavy load.

use std::collections::VecDeque;

use super::{Frame, MAX_DATA, Priority, StreamId};

/// Consecutive high-priority frames sent before yielding one slot to queued
/// background data, preventing starvation under sustained foreground traffic.
const HIGH_BURST: usize = 16;

/// A frame's kind, stream, and length prefix on the wire.
const HEADER: usize = 9;

pub(super) enum Out {
    Frame(Frame),
    /// The stream's pending credit grant, read when it is sent.
    Grant(StreamId),
}

impl Out {
    /// Its approximate bytes on the wire, which is what it holds while queued.
    pub(super) fn cost(&self) -> usize {
        match self {
            Self::Frame(frame) => Self::cost_of(frame),
            Self::Grant(_) => HEADER + 4,
        }
    }

    pub(super) fn cost_of(frame: &Frame) -> usize {
        HEADER
            + match frame {
                Frame::Hello(hello) => {
                    if hello.version == super::VERSION_V1 {
                        16
                    } else {
                        20
                    }
                }
                Frame::Open { .. } => 32,
                Frame::Data { bytes, .. } | Frame::DataCompressed { bytes, .. } => bytes.len(),
                Frame::Credit { .. } => 4,
                Frame::Close { .. } | Frame::SetPriority { .. } => 1,
            }
    }

    fn stream_id(&self) -> Option<StreamId> {
        match self {
            Self::Frame(
                Frame::Open { stream, .. }
                | Frame::Data { stream, .. }
                | Frame::DataCompressed { stream, .. }
                | Frame::Credit { stream, .. }
                | Frame::Close { stream, .. }
                | Frame::SetPriority { stream, .. },
            ) => Some(*stream),
            Self::Frame(Frame::Hello(_)) => None,
            Self::Grant(stream) => Some(*stream),
        }
    }
}

#[derive(Default)]
pub(super) struct OutQueue {
    control: VecDeque<Out>,
    high: VecDeque<Out>,
    background: VecDeque<Out>,
    high_streak: usize,
}

impl OutQueue {
    pub(super) fn is_empty(&self) -> bool {
        self.control.is_empty() && self.high.is_empty() && self.background.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.control.clear();
        self.high.clear();
        self.background.clear();
        self.high_streak = 0;
    }

    pub(super) fn push_control(&mut self, out: Out) {
        self.control.push_back(out);
    }

    pub(super) fn push_data(&mut self, priority: Priority, out: Out) {
        self.lane_mut(priority).push_back(out);
    }

    /// Places a `Close` frame behind any queued data for the same stream so a
    /// peer always reads everything written before seeing EOF; otherwise sends
    /// it in the control lane immediately.
    pub(super) fn push_close(&mut self, stream: StreamId, out: Out) {
        if self
            .high
            .iter()
            .any(|item| item.stream_id() == Some(stream))
        {
            self.high.push_back(out);
        } else if self
            .background
            .iter()
            .any(|item| item.stream_id() == Some(stream))
        {
            self.background.push_back(out);
        } else {
            self.control.push_back(out);
        }
    }

    /// Appends `chunk` to the back of `priority`'s lane when it is a `Data`
    /// frame for `stream` and the combined payload stays within [`MAX_DATA`].
    pub(super) fn try_coalesce(
        &mut self,
        stream: StreamId,
        priority: Priority,
        chunk: &[u8],
    ) -> bool {
        match self.lane_mut(priority).back_mut() {
            Some(Out::Frame(Frame::Data {
                stream: queued_stream,
                bytes,
            })) if *queued_stream == stream && bytes.len() + chunk.len() <= MAX_DATA => {
                bytes.extend_from_slice(chunk);
                true
            }
            _ => false,
        }
    }

    /// Moves all queued frames for `stream` from its previous lane into
    /// `new_priority`'s lane while preserving exact per-stream FIFO order.
    pub(super) fn reprioritize(&mut self, stream: StreamId, new_priority: Priority) {
        let (from, to) = match new_priority {
            Priority::High => (&mut self.background, &mut self.high),
            Priority::Background => (&mut self.high, &mut self.background),
        };
        if !from.iter().any(|item| item.stream_id() == Some(stream)) {
            return;
        }
        let mut kept = VecDeque::with_capacity(from.len());
        while let Some(item) = from.pop_front() {
            if item.stream_id() == Some(stream) {
                to.push_back(item);
            } else {
                kept.push_back(item);
            }
        }
        *from = kept;
    }

    /// Dequeues the next outbound frame: control first, then high-priority
    /// data (up to [`HIGH_BURST`] in a row while background waits), then
    /// background data.
    pub(super) fn pop_next(&mut self) -> Option<Out> {
        if let Some(out) = self.control.pop_front() {
            return Some(out);
        }
        if !self.high.is_empty() && (self.background.is_empty() || self.high_streak < HIGH_BURST) {
            self.high_streak += 1;
            return self.high.pop_front();
        }
        if let Some(out) = self.background.pop_front() {
            self.high_streak = 0;
            return Some(out);
        }
        if let Some(out) = self.high.pop_front() {
            self.high_streak = 1;
            return Some(out);
        }
        None
    }

    fn lane_mut(&mut self, priority: Priority) -> &mut VecDeque<Out> {
        match priority {
            Priority::High => &mut self.high,
            Priority::Background => &mut self.background,
        }
    }
}
