//! One side of a multiplexed connection: its streams, the frames waiting to
//! go out, and the credit each stream may still send. The state's lock is
//! never held across I/O or payload compression, so a stream closes or changes
//! priority from any thread at once.

use std::{
    collections::{HashMap, VecDeque},
    io::{self, Read, Write},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use super::{
    CloseReason, Error, Features, Frame, Hello, MAX_DATA, MAX_STREAMS, Priority, Result, StreamId,
    VERSION, VERSION_V1, WINDOW,
    frame::{DATA_COMPRESSED, SET_PRIORITY, compress_payload, decompress_payload},
    queue::{Out, OutQueue},
};
use crate::EndpointId;

/// One side of a multiplexed connection. Clones share it.
#[derive(Clone)]
pub struct Mux {
    shared: Arc<Shared>,
}

/// One multiplexed connection to a chat. Clones share it; it stays open
/// until [`Stream::close`], which every owner calls when done.
#[derive(Clone)]
pub struct Stream {
    shared: Arc<Shared>,
    id: StreamId,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Client,
    Host,
}

struct State {
    role: Role,
    streams: HashMap<StreamId, Entry>,
    /// Frames to send, prioritized by control / high / background, costing
    /// `queued` bytes in all. A peer that stops reading would let replies and
    /// closed streams' data pile up, so past [`State::max_queued`] the
    /// connection ends instead.
    out: OutQueue,
    queued: usize,
    /// Streams the client opened that the host has not taken yet.
    accepted: VecDeque<(StreamId, EndpointId)>,
    /// The client's last opened stream; the host's last seen.
    last_id: StreamId,
    /// The most streams open at once: the host's, as its greeting says.
    max_streams: usize,
    /// Capabilities negotiated for this connection (`Features::NONE` for v1).
    features: Features,
    hello: Option<Hello>,
    ended: Option<End>,
    /// Since when no stream has been open.
    idle_since: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// Shut down or closed by the peer between frames.
    Clean,
    Failed,
}

struct Entry {
    inbound: VecDeque<u8>,
    /// Bytes this side may still send.
    credit: u32,
    /// Bytes the peer sent that it has not yet been given back.
    outstanding: u32,
    /// Bytes read that a queued grant will return.
    grant: u32,
    granting: bool,
    /// Outbound scheduling priority for this stream's data frames.
    priority: Priority,
    /// Set once the peer closed the stream.
    remote: Option<CloseReason>,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            inbound: VecDeque::new(),
            credit: 0,
            outstanding: 0,
            grant: 0,
            granting: false,
            priority: Priority::High,
            remote: None,
        }
    }
}

/// Room in a connection's queue for frames other than data, beyond every
/// stream's window: opens, grants, closes, priority updates, and refusals.
const MAX_CONTROL: usize = 64 * 1024;
/// Consumed bytes accumulated before returning a `Credit` frame. Batching at
/// a quarter of [`WINDOW`] avoids sending a control frame for every small read
/// while keeping the peer's send window fed without stalling.
const CREDIT_THRESHOLD: u32 = WINDOW / 4;
/// Read buffer size for the multiplexed byte stream.
const READ_BUFFER: usize = 64 * 1024;

impl Mux {
    /// The client side: it opens streams once the host greets. Automatically
    /// negotiates v2 capabilities if the host advertises them, or runs in v1
    /// compatibility mode against older hosts.
    pub fn client() -> Self {
        Self::new(Role::Client, MAX_STREAMS, Features::NONE, None)
    }

    /// The host side (v2 with all supported capabilities), carrying at most
    /// `max_streams` streams; its greeting is the first frame it sends.
    pub fn host(max_streams: usize) -> Self {
        Self::host_with_features(max_streams, Features::ALL)
    }

    /// The host side in v1 compatibility mode (16-byte greeting, no priority
    /// frames or compression) for older clients.
    pub fn host_v1(max_streams: usize) -> Self {
        Self::new(
            Role::Host,
            max_streams,
            Features::NONE,
            Some(Frame::hello_v1(max_streams)),
        )
    }

    /// The host side advertising an explicit v2 capability subset.
    pub fn host_with_features(max_streams: usize, features: Features) -> Self {
        let features = features.intersect(Features::ALL);
        Self::new(
            Role::Host,
            max_streams,
            features,
            Some(Frame::hello_with(VERSION, max_streams, features)),
        )
    }

    fn new(role: Role, max_streams: usize, features: Features, greeting: Option<Frame>) -> Self {
        let mut out = OutQueue::default();
        let queued = greeting.as_ref().map_or(0, Out::cost_of);
        if let Some(frame) = greeting {
            out.push_control(Out::Frame(frame));
        }
        let state = State {
            role,
            streams: HashMap::new(),
            queued,
            out,
            accepted: VecDeque::new(),
            last_id: 0,
            max_streams,
            features,
            hello: None,
            ended: None,
            idle_since: Some(Instant::now()),
        };
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(state),
                changed: Condvar::new(),
            }),
        }
    }

    /// Capabilities negotiated for this connection (`Features::NONE` for v1).
    pub fn negotiated_features(&self) -> Features {
        self.shared.lock().features
    }

    /// Writes queued frames to `writer` until the connection ends, flushing
    /// whenever nothing more is queued. Compression runs outside the state
    /// lock so streams never block on deflate work.
    pub fn send_loop(&self, mut writer: impl Write) -> Result<()> {
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let (frame, compress, more) = {
                let mut state = self.shared.lock();
                let frame = loop {
                    if state.ended.is_some() {
                        return Ok(());
                    }
                    match state.out.pop_next() {
                        Some(out) => {
                            state.queued = state.queued.saturating_sub(out.cost());
                            if let Some(frame) = state.frame(out) {
                                break frame;
                            }
                        }
                        None => state = self.shared.wait(state),
                    }
                };
                let compress = state.features.contains(Features::COMPRESSION);
                let more = !state.out.is_empty();
                (frame, compress, more)
            };
            let frame = match frame {
                Frame::Data { stream, bytes: raw } if compress => match compress_payload(&raw) {
                    Some(compressed) => Frame::DataCompressed {
                        stream,
                        bytes: compressed,
                    },
                    None => Frame::Data { stream, bytes: raw },
                },
                other => other,
            };
            frame.encode(&mut bytes)?;
            let written = writer
                .write_all(&bytes)
                .and_then(|()| if more { Ok(()) } else { writer.flush() });
            if let Err(error) = written {
                self.end(End::Failed);
                return Err(error.into());
            }
        }
    }

    /// Reads frames from `reader` and applies them until the peer closes or
    /// breaks the protocol; either way the connection then ends. Decompression
    /// runs outside the state lock.
    pub fn receive_loop(&self, reader: impl Read) -> Result<()> {
        let mut reader = io::BufReader::with_capacity(READ_BUFFER, reader);
        let result = loop {
            match Frame::read_from(&mut reader) {
                Ok(Some(frame)) => {
                    let frame = match frame {
                        Frame::DataCompressed { stream, bytes } => {
                            if !self.shared.lock().features.contains(Features::COMPRESSION) {
                                break Err(Error::Unexpected(DATA_COMPRESSED));
                            }
                            match decompress_payload(&bytes) {
                                Ok(raw) => Frame::Data { stream, bytes: raw },
                                Err(error) => break Err(error),
                            }
                        }
                        other => other,
                    };
                    if let Err(error) = self.apply(frame) {
                        break Err(error);
                    }
                }
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        self.end(if result.is_ok() {
            End::Clean
        } else {
            End::Failed
        });
        result
    }

    fn apply(&self, frame: Frame) -> Result<()> {
        let mut state = self.shared.lock();
        let role = state.role;
        match frame {
            Frame::Hello(hello) => {
                if role != Role::Client || state.hello.is_some() {
                    return Err(Error::Unexpected(1));
                }
                match hello.version {
                    VERSION_V1 => {
                        state.features = Features::NONE;
                    }
                    VERSION => {
                        state.features = hello.features.intersect(Features::ALL);
                    }
                    other => return Err(Error::Version(other)),
                }
                state.max_streams = state.max_streams.min(hello.max_streams as usize);
                state.hello = Some(hello);
            }
            Frame::Open { stream, endpoint } => {
                if role != Role::Host {
                    return Err(Error::Unexpected(2));
                }
                if stream <= state.last_id {
                    return Err(Error::Order(stream));
                }
                state.last_id = stream;
                if state.streams.len() >= state.max_streams {
                    let refusal = Out::Frame(Frame::Close {
                        stream,
                        reason: CloseReason::Limit,
                    });
                    if !state.queue_control(refusal) {
                        return Err(Error::Backlog);
                    }
                } else {
                    state.add(stream, Priority::High);
                    state.accepted.push_back((stream, endpoint));
                }
            }
            Frame::Data { stream, bytes } => {
                let Some(entry) = state.streams.get_mut(&stream) else {
                    return Ok(());
                };
                let len = u32::try_from(bytes.len()).map_err(|_| Error::Credit(stream))?;
                match entry.outstanding.checked_add(len) {
                    Some(outstanding) if outstanding <= WINDOW && entry.remote.is_none() => {
                        entry.outstanding = outstanding;
                        entry.inbound.extend(bytes);
                    }
                    _ => return Err(Error::Credit(stream)),
                }
            }
            Frame::DataCompressed { .. } => {
                return Err(Error::Unexpected(DATA_COMPRESSED));
            }
            Frame::Credit { stream, bytes } => {
                let Some(entry) = state.streams.get_mut(&stream) else {
                    return Ok(());
                };
                match entry.credit.checked_add(bytes) {
                    Some(credit) if credit <= WINDOW => entry.credit = credit,
                    _ => return Err(Error::Credit(stream)),
                }
            }
            Frame::Close { stream, reason } => {
                if let Some(entry) = state.streams.get_mut(&stream) {
                    entry.remote.get_or_insert(reason);
                }
            }
            Frame::SetPriority { stream, priority } => {
                if role != Role::Host || !state.features.contains(Features::PRIORITY) {
                    return Err(Error::Unexpected(SET_PRIORITY));
                }
                if let Some(entry) = state.streams.get_mut(&stream)
                    && entry.priority != priority
                {
                    entry.priority = priority;
                    state.out.reprioritize(stream, priority);
                }
            }
        }
        drop(state);
        self.shared.changed.notify_all();
        Ok(())
    }

    /// Waits until the host greets, the connection ends, or `timeout`
    /// passes. A peer that ends first is no multiplexer, such as an older
    /// program refusing the subcommand.
    pub fn wait_hello(&self, timeout: Duration) -> Result<Hello> {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.lock();
        loop {
            if let Some(hello) = state.hello {
                return Ok(hello);
            }
            if state.ended.is_some() {
                return Err(Error::NotMultiplexer);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            state = self.shared.wait_for(state, left);
        }
    }

    /// Opens a stream to the chat at `endpoint` with [`Priority::High`]; the
    /// client's side only.
    pub fn open(&self, endpoint: &EndpointId) -> Result<Stream> {
        self.open_with_priority(endpoint, Priority::High)
    }

    /// Opens a stream to the chat at `endpoint` with an explicit initial
    /// [`Priority`]; the client's side only.
    pub fn open_with_priority(&self, endpoint: &EndpointId, priority: Priority) -> Result<Stream> {
        let mut state = self.shared.lock();
        if state.ended.is_some() {
            return Err(Error::Ended);
        }
        if state.role != Role::Client || state.hello.is_none() {
            return Err(Error::Unexpected(2));
        }
        if state.streams.len() >= state.max_streams {
            return Err(Error::Limit);
        }
        let id = state.last_id.checked_add(1).ok_or(Error::Limit)?;
        state.last_id = id;
        state.add(id, priority);
        let opening = Out::Frame(Frame::Open {
            stream: id,
            endpoint: endpoint.clone(),
        });
        if !state.queue_control(opening) {
            drop(state);
            self.shared.changed.notify_all();
            return Err(Error::Backlog);
        }
        // Host defaults newly accepted streams to `Priority::High`, so notify
        // immediately when opening as `Background` on a priority-capable host.
        if priority != Priority::High && state.features.contains(Features::PRIORITY) {
            let set = Out::Frame(Frame::SetPriority {
                stream: id,
                priority,
            });
            if !state.queue_control(set) {
                drop(state);
                self.shared.changed.notify_all();
                return Err(Error::Backlog);
            }
        }
        drop(state);
        self.shared.changed.notify_all();
        Ok(Stream {
            shared: self.shared.clone(),
            id,
        })
    }

    /// The next stream the client opened, or `None` once the connection
    /// ended; the host's side only.
    pub fn accept(&self) -> Option<(EndpointId, Stream)> {
        let mut state = self.shared.lock();
        loop {
            if state.ended.is_some() {
                return None;
            }
            if let Some((id, endpoint)) = state.accepted.pop_front() {
                let stream = Stream {
                    shared: self.shared.clone(),
                    id,
                };
                return Some((endpoint, stream));
            }
            state = self.shared.wait(state);
        }
    }

    /// Returns once the connection ended, ending it once it has carried no
    /// stream for `idle`. The check and the end happen under one lock, so
    /// a stream opened meanwhile either keeps it up or finds it ended.
    pub fn end_when_idle(&self, idle: Duration) {
        let mut state = self.shared.lock();
        loop {
            if state.ended.is_some() {
                return;
            }
            state = match state.idle_since {
                Some(since) if since.elapsed() >= idle => {
                    state.finish(End::Clean);
                    drop(state);
                    self.shared.changed.notify_all();
                    return;
                }
                Some(since) => self
                    .shared
                    .wait_for(state, idle.saturating_sub(since.elapsed())),
                None => self.shared.wait(state),
            };
        }
    }

    /// Streams open now.
    pub fn streams(&self) -> usize {
        self.shared.lock().streams.len()
    }

    pub fn is_ended(&self) -> bool {
        self.shared.lock().ended.is_some()
    }

    /// Ends the connection: streams read their end, writes fail, and the
    /// loops return. Never waits for I/O.
    pub fn shutdown(&self) {
        self.end(End::Clean);
    }

    fn end(&self, end: End) {
        self.shared.lock().finish(end);
        self.shared.changed.notify_all();
    }
}

impl std::fmt::Debug for Mux {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.shared.lock();
        formatter
            .debug_struct("Mux")
            .field("streams", &state.streams.len())
            .field("features", &state.features)
            .field("ended", &state.ended.is_some())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Stream")
            .field("id", &self.id)
            .finish()
    }
}

impl State {
    fn reserve(&mut self, cost: usize) -> bool {
        let queued = self.queued.saturating_add(cost);
        if queued > self.max_queued() {
            self.finish(End::Failed);
            return false;
        }
        self.queued = queued;
        true
    }

    fn queue_control(&mut self, out: Out) -> bool {
        if !self.reserve(out.cost()) {
            return false;
        }
        self.out.push_control(out);
        true
    }

    fn queue_data(&mut self, priority: Priority, out: Out) -> bool {
        if !self.reserve(out.cost()) {
            return false;
        }
        self.out.push_data(priority, out);
        true
    }

    fn queue_close(&mut self, stream: StreamId, out: Out) -> bool {
        if !self.reserve(out.cost()) {
            return false;
        }
        self.out.push_close(stream, out);
        true
    }

    /// The most bytes queued at once: every stream's full window of data,
    /// and room for the small frames that go with them.
    fn max_queued(&self) -> usize {
        self.max_streams
            .max(1)
            .saturating_mul(WINDOW as usize)
            .saturating_add(MAX_CONTROL)
    }

    fn finish(&mut self, end: End) {
        self.ended.get_or_insert(end);
        self.out.clear();
        self.queued = 0;
        self.accepted.clear();
    }

    fn add(&mut self, id: StreamId, priority: Priority) {
        self.idle_since = None;
        self.streams.insert(
            id,
            Entry {
                credit: WINDOW,
                priority,
                ..Entry::default()
            },
        );
    }

    /// The frame `out` stands for; a grant whose stream closed is none.
    fn frame(&mut self, out: Out) -> Option<Frame> {
        match out {
            Out::Frame(frame) => Some(frame),
            Out::Grant(stream) => {
                let entry = self.streams.get_mut(&stream)?;
                entry.granting = false;
                let bytes = std::mem::take(&mut entry.grant);
                entry.outstanding = entry.outstanding.saturating_sub(bytes);
                (bytes > 0).then_some(Frame::Credit { stream, bytes })
            }
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_for<'a>(&self, state: MutexGuard<'a, State>, time: Duration) -> MutexGuard<'a, State> {
        self.changed
            .wait_timeout(state, time)
            .map_or_else(|error| error.into_inner().0, |(state, _)| state)
    }
}

impl Stream {
    pub fn id(&self) -> StreamId {
        self.id
    }

    /// The stream's current scheduling priority.
    pub fn priority(&self) -> Priority {
        self.shared
            .lock()
            .streams
            .get(&self.id)
            .map_or(Priority::Background, |entry| entry.priority)
    }

    /// Updates this stream's scheduling priority on this side, and on the
    /// client side notifies the host when [`Features::PRIORITY`] was
    /// negotiated. Never blocks on I/O.
    pub fn set_priority(&self, priority: Priority) {
        let mut state = self.shared.lock();
        let Some(entry) = state.streams.get_mut(&self.id) else {
            return;
        };
        if entry.priority == priority {
            return;
        }
        entry.priority = priority;
        state.out.reprioritize(self.id, priority);
        if state.role == Role::Client
            && state.features.contains(Features::PRIORITY)
            && state.ended.is_none()
        {
            state.queue_control(Out::Frame(Frame::SetPriority {
                stream: self.id,
                priority,
            }));
        }
        drop(state);
        self.shared.changed.notify_all();
    }

    /// Closes the stream for every clone: reads end, writes fail, and the
    /// peer is told. Never waits for I/O.
    pub fn close(&self) {
        self.close_with(CloseReason::Ended);
    }

    /// [`Self::close`], telling the peer why.
    pub fn close_with(&self, reason: CloseReason) {
        let mut state = self.shared.lock();
        let Some(entry) = state.streams.remove(&self.id) else {
            return;
        };
        if entry.remote.is_none() && state.ended.is_none() {
            state.queue_close(
                self.id,
                Out::Frame(Frame::Close {
                    stream: self.id,
                    reason,
                }),
            );
        }
        if state.streams.is_empty() {
            state.idle_since = Some(Instant::now());
        }
        drop(state);
        self.shared.changed.notify_all();
    }
}

/// What a stream the peer closed reads once its data is taken.
fn closed(reason: CloseReason) -> io::Result<usize> {
    match reason {
        CloseReason::Ended => Ok(0),
        CloseReason::Unreachable => Err(io::ErrorKind::ConnectionRefused.into()),
        CloseReason::Limit => Err(io::ErrorKind::QuotaExceeded.into()),
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut state = self.shared.lock();
        loop {
            let ended = state.ended;
            let Some(entry) = state.streams.get_mut(&self.id) else {
                return Ok(0);
            };
            if !entry.inbound.is_empty() {
                let read = entry.inbound.len().min(buffer.len());
                for (slot, byte) in buffer.iter_mut().zip(entry.inbound.drain(..read)) {
                    *slot = byte;
                }
                // At most the window, which fits a u32.
                entry.grant = entry
                    .grant
                    .saturating_add(u32::try_from(read).unwrap_or(u32::MAX));
                if !entry.granting && entry.grant >= CREDIT_THRESHOLD && ended.is_none() {
                    entry.granting = true;
                    state.queue_control(Out::Grant(self.id));
                    self.shared.changed.notify_all();
                }
                return Ok(read);
            }
            if let Some(reason) = entry.remote {
                return closed(reason);
            }
            match ended {
                Some(End::Clean) => return Ok(0),
                Some(End::Failed) => return Err(io::ErrorKind::ConnectionAborted.into()),
                None => state = self.shared.wait(state),
            }
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut state = self.shared.lock();
        loop {
            let ended = state.ended.is_some();
            let entry = match state.streams.get_mut(&self.id) {
                Some(entry) if entry.remote.is_none() && !ended => entry,
                _ => return Err(io::ErrorKind::BrokenPipe.into()),
            };
            if entry.credit == 0 {
                state = self.shared.wait(state);
                continue;
            }
            let priority = entry.priority;
            let len = buffer
                .len()
                .min(MAX_DATA)
                .min(usize::try_from(entry.credit).unwrap_or(usize::MAX));
            // `len` is at most the credit, a u32.
            entry.credit -= u32::try_from(len).unwrap_or(entry.credit);
            let chunk = &buffer[..len];
            // Coalesce with this stream's last queued data while it fits.
            let fits = state.queued.saturating_add(len) <= state.max_queued();
            let queued = if fits && state.out.try_coalesce(self.id, priority, chunk) {
                state.queued += len;
                true
            } else {
                state.queue_data(
                    priority,
                    Out::Frame(Frame::Data {
                        stream: self.id,
                        bytes: chunk.to_vec(),
                    }),
                )
            };
            drop(state);
            self.shared.changed.notify_all();
            if !queued {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            return Ok(len);
        }
    }

    /// Queued data goes out as soon as the sender gets to it.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
