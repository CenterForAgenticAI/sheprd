//! One connection to a chat program. A reader thread connects, starts a
//! writer thread, and reads; the window only ever polls and queues, through
//! bounded channels, so no socket I/O or thread join reaches the UI thread.
//! The endpoint is `sheprd_client::private_endpoint`: a socket on Unix, and on
//! Windows a pipe checked to be this user's before anything is sent. A chat
//! on an SSH host is reached through a child process instead, `ssh` running
//! `herdr-acp connect` there, whose standard streams carry the same frames,
//! or a stream of the host's one multiplexer ([`mux`]) where it has one.
//! A reader that gets ahead of the window by [`MAX_EVENTS`] messages gives the
//! connection up rather than buffering more, and the window reconnects from
//! its cursor.

mod mux;
mod progress;
mod stderr;

pub(super) use mux::{multiplexed, prewarm as prewarm_mux};
pub(crate) use progress::Reading;
use progress::{CountingReader, Progress};

use super::{Error, MAX_EVENTS, MAX_PENDING, Result};
use sheprd_chat_protocol::{
    ClientKind, ClientMessage, Cursor, REVISION, ServerMessage, VERSION, mux::Priority, read_frame,
    write_frame,
};
use sheprd_client::private_endpoint::Connection;

use std::{
    collections::VecDeque,
    io::{BufReader, BufWriter, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

/// How long connecting waits for a free pipe instance on Windows.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// Most recent entries requested in an initial `ServerMessage::Snapshot` so
/// cold opens arrive quickly and page older history on demand via `LoadHistory`.
pub(crate) const INITIAL_TAIL: u32 = 64;

/// Commands queued for the writer: room for every command a session may
/// have waiting, resent on a new connection, and as many more.
const MAX_COMMANDS: usize = 2 * MAX_PENDING;

/// What one poll of a link found.
#[derive(Debug, Default)]
pub(crate) struct Polled {
    pub(crate) messages: Vec<ServerMessage>,
    /// Why the connection ended, once every message before it was taken.
    pub(crate) end: Option<Error>,
}

/// How a link reaches its program.
pub(crate) enum Dial {
    /// The program's private endpoint on this machine.
    Socket(PathBuf),
    /// A child whose stdin and stdout carry the connection, such as `ssh`
    /// running `herdr-acp connect` on the program's host.
    Process(Command),
    Remote(sheprd_client::ConnectTarget, String),
    /// A script run on an SSH host over the host's shared stream master
    /// (`sheprd_client::SshLane::Stream`), so a window's chats on one host
    /// take one login, not one each. A relay host's every login is a dial
    /// the relay counts, and a dozen chats reconnecting would use up its
    /// rate limit. Resolved on the reader thread: it may wait for the master.
    Ssh(String, String),
    /// The chat with this endpoint id on an SSH host, over the host's
    /// multiplexer, so all its chats share one channel; or, when the host
    /// has none, over [`Self::Ssh`] running `connect`.
    Mux(String, sheprd_chat_protocol::EndpointId),
}

impl From<PathBuf> for Dial {
    fn from(path: PathBuf) -> Self {
        Self::Socket(path)
    }
}

/// Ends a connection from any thread without waiting: shuts the socket
/// down, or kills the child, whose reader then reaps it.
enum Closer {
    Socket(sheprd_client::private_endpoint::Closer),
    Process(Arc<Mutex<Child>>),
    Stream(sheprd_chat_protocol::mux::Stream),
}

impl Closer {
    fn try_clone(&self) -> std::io::Result<Self> {
        Ok(match self {
            Self::Socket(closer) => Self::Socket(closer.try_clone()?),
            Self::Process(child) => Self::Process(child.clone()),
            Self::Stream(stream) => Self::Stream(stream.clone()),
        })
    }

    fn close(&self) {
        match self {
            Self::Socket(closer) => closer.close(),
            Self::Stream(stream) => stream.close(),
            // Held only while the reader reaps a child already killed.
            Self::Process(child) => {
                if let Ok(mut child) = child.try_lock() {
                    let _ = child.kill();
                }
            }
        }
    }

    /// Reaps a killed child; called only from the reader thread.
    fn reap(&self) {
        if let Self::Process(child) = self
            && let Ok(mut child) = child.lock()
        {
            let _ = child.wait();
        }
    }
}

type Parts = (
    Box<dyn Read + Send>,
    Box<dyn Write + Send>,
    Closer,
    Option<stderr::Tail>,
);

/// Connects as `dial` says, into a reader, a writer, and their closer.
fn open(dial: Dial) -> std::io::Result<Parts> {
    match dial {
        Dial::Socket(path) => {
            let (reader, writer, closer) = Connection::connect(&path, CONNECT_TIMEOUT)?.split()?;
            Ok((
                Box::new(reader),
                Box::new(writer),
                Closer::Socket(closer),
                None,
            ))
        }
        Dial::Process(mut command) => {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let tail = child.stderr.take().and_then(stderr::Tail::watch);
            let streams = child.stdout.take().zip(child.stdin.take());
            let closer = Closer::Process(Arc::new(Mutex::new(child)));
            let Some((stdout, stdin)) = streams else {
                closer.close();
                closer.reap();
                return Err(std::io::ErrorKind::BrokenPipe.into());
            };
            Ok((Box::new(stdout), Box::new(stdin), closer, tail))
        }
        Dial::Remote(..) | Dial::Ssh(..) | Dial::Mux(..) => {
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
}

/// Bounded command queue shared by [`Link`], its reader thread, and its
/// writer thread. Closing wakes the writer immediately even while [`Link`]
/// is still alive, so Windows named-pipe handles are released as soon as the
/// reader gives up (for example on [`Error::Overflow`]).
struct CommandQueue {
    state: Mutex<CommandState>,
    ready: Condvar,
}

#[derive(Default)]
struct CommandState {
    closed: bool,
    queued: VecDeque<ClientMessage>,
}

impl CommandQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new(CommandState::default()),
            ready: Condvar::new(),
        }
    }

    fn try_send(&self, message: ClientMessage) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.closed {
            return Err(Error::NotAttached);
        }
        if state.queued.len() >= MAX_COMMANDS {
            return Err(Error::Busy);
        }
        state.queued.push_back(message);
        self.ready.notify_one();
        Ok(())
    }

    fn recv(&self) -> Option<ClientMessage> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if state.closed {
                return None;
            }
            if let Some(message) = state.queued.pop_front() {
                return Some(message);
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.closed = true;
        state.queued.clear();
        self.ready.notify_all();
    }
}

pub(crate) struct Link {
    commands: Arc<CommandQueue>,
    events: Receiver<ServerMessage>,
    end: Arc<Mutex<Option<Error>>>,
    socket: Arc<Socket>,
}

struct SocketState {
    closed: bool,
    closer: Option<Closer>,
    priority: Priority,
}

/// The connection's closer and stream priority, kept so dropping the link
/// closes it at once and changing pane focus updates the mux priority without
/// waiting for I/O.
struct Socket {
    closed: AtomicBool,
    priority: AtomicU8,
    progress: Arc<Progress>,
    state: Mutex<SocketState>,
}

impl Default for Socket {
    fn default() -> Self {
        Self {
            closed: AtomicBool::new(false),
            priority: AtomicU8::new(priority_byte(Priority::Background)),
            progress: Arc::default(),
            state: Mutex::new(SocketState {
                closed: false,
                closer: None,
                priority: Priority::Background,
            }),
        }
    }
}

fn priority_byte(priority: Priority) -> u8 {
    match priority {
        Priority::Background => 0,
        Priority::High => 1,
    }
}

fn priority_from_byte(byte: u8) -> Priority {
    match byte {
        1 => Priority::High,
        _ => Priority::Background,
    }
}

impl Socket {
    fn priority(&self) -> Priority {
        priority_from_byte(self.priority.load(Ordering::Acquire))
    }

    /// Updates the desired stream priority, forwarding immediately if the
    /// multiplexed stream is already open. Serialized with [`Self::attach`] so
    /// a concurrent attach never overwrites a newer priority. Never blocks on
    /// I/O.
    fn set_priority(&self, priority: Priority) {
        if let Ok(mut state) = self.state.lock() {
            state.priority = priority;
            self.priority
                .store(priority_byte(priority), Ordering::Release);
            if let Some(Closer::Stream(stream)) = state.closer.as_ref() {
                stream.set_priority(priority);
            }
        }
    }

    /// Keeps `closer`, applying the latest priority under the same lock so
    /// concurrent [`Self::set_priority`] calls cannot reorder, and closing
    /// outside the lock if the link was dropped while connecting.
    fn attach(&self, closer: &Closer) {
        let clone = closer.try_clone().ok();
        let close_now = match self.state.lock() {
            Ok(mut state) => {
                if state.closed {
                    true
                } else {
                    if let Some(clone) = clone {
                        state.closer = Some(clone);
                    }
                    if let Closer::Stream(stream) = closer {
                        stream.set_priority(state.priority);
                    }
                    false
                }
            }
            Err(_) => self.closed.load(Ordering::Acquire),
        };
        if close_now {
            closer.close();
        }
    }

    /// Marks the socket closed and closes any attached handle outside the lock.
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let closer = self.state.lock().ok().and_then(|mut state| {
            state.closed = true;
            state.closer.take()
        });
        if let Some(closer) = closer {
            closer.close();
        }
    }
}

impl Link {
    /// Starts connecting to the program `dial` reaches, resuming after
    /// `since`. `resend` goes out right after the greeting: commands an
    /// earlier connection may not have delivered, which the program runs once.
    #[cfg(test)]
    pub(crate) fn start(
        dial: impl Into<Dial>,
        since: Option<Cursor>,
        resend: impl IntoIterator<Item = ClientMessage>,
    ) -> Result<Self> {
        Self::start_for_pane(String::new(), dial, since, resend)
    }

    /// [`Self::start`], tagging log lines with the chat's `pane` id.
    pub(crate) fn start_for_pane(
        pane: String,
        dial: impl Into<Dial>,
        since: Option<Cursor>,
        resend: impl IntoIterator<Item = ClientMessage>,
    ) -> Result<Self> {
        let dial = dial.into();
        let commands = Arc::new(CommandQueue::new());
        for message in resend {
            commands.try_send(message)?;
        }
        let (sender, events) = mpsc::sync_channel(MAX_EVENTS);
        let end = Arc::new(Mutex::new(None));
        let socket = Arc::new(Socket::default());
        let (thread_commands, thread_end, thread_socket) =
            (commands.clone(), end.clone(), socket.clone());
        thread::Builder::new()
            .name("herdr-gui-chat".into())
            .spawn(move || {
                let error = run(
                    &pane,
                    dial,
                    since,
                    &thread_commands,
                    &sender,
                    &thread_socket,
                );
                thread_commands.close();
                if let Ok(mut slot) = thread_end.lock() {
                    *slot = Some(error);
                }
                // The sender drops after the reason is stored, so a window
                // that sees the channel close always finds it.
                drop(sender);
            })
            .map_err(Error::Spawn)?;
        Ok(Self {
            commands,
            events,
            end,
            socket,
        })
    }

    /// Queues `message` for the writer without waiting.
    pub(crate) fn send(&self, message: ClientMessage) -> Result<()> {
        self.commands.try_send(message)
    }

    /// What the connection has read so far.
    pub(crate) fn reading(&self) -> Reading {
        self.socket.progress.reading()
    }

    /// Updates this link's multiplexed stream priority without waiting for I/O.
    pub(crate) fn set_priority(&self, priority: Priority) {
        self.socket.set_priority(priority);
    }

    #[cfg(test)]
    pub(crate) fn priority(&self) -> Priority {
        self.socket.priority()
    }

    /// Takes at most `budget` messages, and the reason the connection ended
    /// once none are left before it.
    pub(crate) fn poll(&self, budget: usize) -> Polled {
        let mut polled = Polled::default();
        while polled.messages.len() < budget {
            match self.events.try_recv() {
                Ok(message) => polled.messages.push(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let end = self.end.try_lock().ok().and_then(|mut end| end.take());
                    polled.end = Some(end.unwrap_or(Error::Closed));
                    break;
                }
            }
        }
        polled
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.commands.close();
        self.socket.close();
    }
}

/// The reader thread: connects, greets through the writer, and reads until
/// the connection ends, returning why.
fn run(
    pane: &str,
    dial: Dial,
    since: Option<Cursor>,
    queued: &Arc<CommandQueue>,
    events: &SyncSender<ServerMessage>,
    socket: &Socket,
) -> Error {
    if socket.closed.load(Ordering::Acquire) {
        return Error::NotAttached;
    }
    if let Dial::Remote(target, script) = dial {
        return super::remote_route::with_command(&target, &script, &socket.closed, |command| {
            run(pane, Dial::Process(command), since, queued, events, socket)
        })
        .unwrap_or_else(Error::Connect);
    }
    if let Dial::Ssh(host, script) = dial {
        // On a relay host, enforce the direct-chat budget across the entire
        // process so multiple windows cannot fill all stream slots and starve
        // `sheprd-acp multiplex` (or keep retrying against an exhausted master).
        let _relay_slot = if sheprd_client::relay_host::is_relay_target(&host) {
            let limit = super::MAX_RELAY_DIRECT_CHATS - usize::from(!mux::refused(&host));
            match relay_direct_budget().try_acquire(&host, limit) {
                Some(slot) => Some(slot),
                None => return Error::NoSharedLogin,
            }
        } else {
            None
        };
        let asked = Instant::now();
        let shared = sheprd_client::shared_script_command_until(
            &host,
            &script,
            sheprd_client::SshLane::Stream,
            Instant::now() + Duration::from_secs(20),
            || socket.closed.load(Ordering::Acquire),
        );
        if socket.closed.load(Ordering::Acquire) {
            return Error::Closed;
        }
        let has_shared = matches!(shared, Ok((_, Some(_))));
        tracing::debug!(
            pane,
            shared = has_shared,
            wait_ms = super::millis_since(asked),
            "Chat asked for a channel on the host's shared SSH connection"
        );
        // The channel stays open until the child below is reaped. Through a
        // relay, every login of a chat's own is a dial, which a window full
        // of chats retrying would run past the relay's rate with: such a
        // chat waits for room on the shared connection instead.
        return match shared {
            Ok((_, None))
                if waits_for_shared(
                    &host,
                    sheprd_client::rides_own_master(&host, sheprd_client::SshLane::Stream),
                ) =>
            {
                tracing::info!(
                    pane,
                    wait_ms = super::millis_since(asked),
                    "Chat waiting for shared SSH connection on relay host"
                );
                Error::NoSharedLogin
            }
            Err(sheprd_client::Error::Ssh(sheprd_client::ssh::Error::Timeout))
                if waits_for_shared(&host, false) =>
            {
                tracing::info!(
                    pane,
                    wait_ms = super::millis_since(asked),
                    "Chat waiting for shared SSH connection on relay host"
                );
                Error::NoSharedLogin
            }
            Ok((command, _channel)) => {
                run(pane, Dial::Process(command), since, queued, events, socket)
            }
            Err(error) => Error::Remote(error),
        };
    }
    if let Dial::Mux(host, endpoint) = dial {
        let asked = Instant::now();
        let report = mux::open_with_priority(&host, &endpoint, socket.priority());
        let stream_id = match &report.opened {
            mux::Opened::Stream(stream) => Some(stream.id()),
            _ => None,
        };
        tracing::debug!(
            pane,
            multiplexed = matches!(report.opened, mux::Opened::Stream(_)),
            wait_for_shared = matches!(report.opened, mux::Opened::WaitForShared),
            stream_id,
            lock_wait_ms = report.lock_wait_ms,
            started_mux = report.started_mux,
            mux_streams = report.mux_streams,
            reason = report.reason,
            open_ms = super::millis_since(asked),
            "Chat asked for a stream on the host's multiplexer"
        );
        let stream = match report.opened {
            mux::Opened::Stream(stream) => stream,
            mux::Opened::WaitForShared => return Error::NoSharedLogin,
            mux::Opened::Direct => {
                let script = super::remote_program_script(&format!("connect {endpoint}"));
                return run(pane, Dial::Ssh(host, script), since, queued, events, socket);
            }
        };
        let parts: Parts = (
            Box::new(stream.clone()),
            Box::new(stream.clone()),
            Closer::Stream(stream),
            None,
        );
        return serve(pane, stream_id, parts, since, queued, events, socket);
    }
    let asked = Instant::now();
    match open(dial) {
        Ok(parts) => {
            tracing::debug!(
                pane,
                open_ms = super::millis_since(asked),
                "Chat link opened"
            );
            serve(pane, None, parts, since, queued, events, socket)
        }
        Err(error) => Error::Connect(error),
    }
}

/// Greets over `parts` through a writer thread, and reads until the
/// connection ends, returning why.
fn serve(
    pane: &str,
    stream_id: Option<sheprd_chat_protocol::mux::StreamId>,
    (reader, writer, closer, tail): Parts,
    since: Option<Cursor>,
    queued: &Arc<CommandQueue>,
    events: &SyncSender<ServerMessage>,
    socket: &Socket,
) -> Error {
    let writer_closer = match closer.try_clone() {
        Ok(writer_closer) => writer_closer,
        Err(error) => {
            closer.close();
            closer.reap();
            return Error::Connect(error);
        }
    };
    socket.attach(&closer);
    let hello = ClientMessage::Hello {
        client: ClientKind::Gui,
        revision: REVISION,
        since,
        version: VERSION,
        drafts: false,
        auth: false,
        initial_tail: INITIAL_TAIL,
        lazy_media: true,
        viewed: false,
        reports: false,
        roles: false,
        time_limits: false,
    };
    let writer_queued = Arc::clone(queued);
    if let Err(error) = thread::Builder::new()
        .name("herdr-gui-chat-writer".into())
        .spawn(move || write(writer, &writer_closer, hello, &writer_queued))
    {
        closer.close();
        return Error::Spawn(error);
    }
    let mut reader = CountingReader::new(BufReader::new(reader), Arc::clone(&socket.progress));
    let started = Instant::now();
    let mut welcome_at: Option<Instant> = None;
    let mut first_snapshot = true;
    let end = loop {
        let frame_start = Instant::now();
        let bytes_before = reader.bytes;
        match read_frame::<_, ServerMessage>(&mut reader) {
            Ok(Some(message)) => {
                let frame_bytes = reader.bytes.saturating_sub(bytes_before);
                let frame_ms = super::millis_since(frame_start);
                let snapshot_info = match &message {
                    ServerMessage::Welcome { .. } if welcome_at.is_none() => {
                        welcome_at = Some(Instant::now());
                        tracing::debug!(
                            pane,
                            stream_id,
                            welcome_ms = super::millis_since(started),
                            read_ms = frame_ms,
                            bytes = frame_bytes,
                            "Chat program greeted"
                        );
                        None
                    }
                    ServerMessage::Snapshot { transcript, .. } => {
                        Some((false, transcript.entries.len()))
                    }
                    ServerMessage::DeltaSnapshot(delta) => Some((true, delta.entries.len())),
                    _ => None,
                };
                match events.try_send(message) {
                    Ok(()) => {
                        if let Some((delta, entries)) = snapshot_info {
                            let snapshot_ms = super::millis_since(started);
                            let after_welcome_ms = welcome_at.map(super::millis_since);
                            if first_snapshot {
                                first_snapshot = false;
                                tracing::info!(
                                    pane,
                                    stream_id,
                                    delta,
                                    snapshot_ms,
                                    after_welcome_ms,
                                    read_ms = frame_ms,
                                    bytes = frame_bytes,
                                    entries,
                                    "Chat snapshot received"
                                );
                            } else {
                                tracing::debug!(
                                    pane,
                                    stream_id,
                                    delta,
                                    snapshot_ms,
                                    read_ms = frame_ms,
                                    bytes = frame_bytes,
                                    entries,
                                    "Chat snapshot received"
                                );
                            }
                        }
                    }
                    Err(TrySendError::Full(_)) => break Error::Overflow,
                    Err(TrySendError::Disconnected(_)) => break Error::NotAttached,
                }
            }
            Ok(None) => break Error::Closed,
            Err(error) => break Error::Read(error),
        }
    };
    // Drop the reader and wake the writer before waiting so the OS pipe/socket
    // handle closes immediately on every platform (including Windows pipes).
    drop(reader);
    closer.close();
    queued.close();
    closer.reap();
    // `ssh` says why a remote chat's connection failed only here.
    if let Some(said) = tail.and_then(stderr::Tail::said) {
        tracing::debug!(
            pane,
            error = %end,
            said,
            "Chat connection's transport said"
        );
    }
    end
}

/// Whether a chat on `host` that got no channel on the host's shared
/// connection waits rather than logging in on its own: a relay host's
/// every login is a dial its rate counts. A master of the user's own, which
/// the direct command rides without another login, carries it instead.
fn waits_for_shared(host: &str, rides_own_master: bool) -> bool {
    sheprd_client::relay_host::is_relay_target(host) && !rides_own_master
}

/// Process-wide counter of active direct (non-multiplexed) chats per relay
/// host, shared across every window so multi-window observed chats leave room
/// for `sheprd-acp multiplex` and `Quick`/`Bulk` commands on the single shared
/// SSH master.
#[derive(Default)]
struct RelayDirectBudget {
    active: Mutex<std::collections::HashMap<String, usize>>,
}

struct RelayDirectSlot {
    budget: &'static RelayDirectBudget,
    host: String,
}

impl RelayDirectBudget {
    fn try_acquire(&'static self, host: &str, limit: usize) -> Option<RelayDirectSlot> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let count = active.entry(host.to_owned()).or_default();
        if *count >= limit {
            return None;
        }
        *count += 1;
        Some(RelayDirectSlot {
            budget: self,
            host: host.to_owned(),
        })
    }
}

impl Drop for RelayDirectSlot {
    fn drop(&mut self) {
        let mut active = self
            .budget
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(count) = active.get_mut(&self.host) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                active.remove(&self.host);
            }
        }
    }
}

fn relay_direct_budget() -> &'static RelayDirectBudget {
    static BUDGET: std::sync::LazyLock<RelayDirectBudget> =
        std::sync::LazyLock::new(RelayDirectBudget::default);
    &BUDGET
}

/// The writer thread: the greeting, then each queued command in order,
/// until the link is dropped, the reader closes, or a write fails.
fn write(writer: impl Write, closer: &Closer, hello: ClientMessage, queued: &CommandQueue) {
    let mut writer = BufWriter::new(writer);
    if write_frame(&mut writer, &hello).is_ok() {
        while let Some(message) = queued.recv() {
            if write_frame(&mut writer, &message).is_err() {
                break;
            }
        }
    }
    queued.close();
    closer.close();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    #[test]
    fn queue_edit_refused_by_a_full_writer_is_never_replayed() {
        use crate::chat::{
            Error,
            link::{CommandQueue, MAX_COMMANDS},
            session::Session,
        };
        use sheprd_chat_protocol::{ClientMessage, Command, CommandId};

        let writer = CommandQueue::new();
        let mut session = Session::default();
        let send = |message| writer.try_send(message);
        let first = session.submit_to(Command::Cancel, send).unwrap();
        for _ in 1..MAX_COMMANDS {
            writer
                .try_send(ClientMessage::Command {
                    id: CommandId::random(),
                    command: Command::Cancel,
                })
                .unwrap();
        }
        let edit = Command::EditQueued {
            id: CommandId::random(),
            edit_token: CommandId::random(),
            text: "revision".into(),
            keep: vec![],
            attachments: vec![],
        };
        assert!(matches!(
            session.submit_to(edit.clone(), send),
            Err(Error::Busy)
        ));
        writer.close();
        let retried = session.submit_to(edit.clone(), send).unwrap();
        assert_eq!(
            session.resend(),
            vec![
                ClientMessage::Command {
                    id: first,
                    command: Command::Cancel
                },
                ClientMessage::Command {
                    id: retried,
                    command: edit
                },
            ]
        );
    }

    #[test]
    fn only_a_relay_hosts_chats_wait_for_its_shared_connection() {
        let relay = "penso@r-c83c5296e5b87858.sheprd.invalid";
        assert!(super::waits_for_shared(relay, false));
        // A master of the user's own carries it without another dial.
        assert!(!super::waits_for_shared(relay, true));
        assert!(!super::waits_for_shared("penso@studio.local", false));
    }

    #[test]
    fn relay_direct_budget_caps_concurrent_direct_chats_across_windows() {
        let budget: &'static super::RelayDirectBudget =
            Box::leak(Box::new(super::RelayDirectBudget::default()));
        let host = "penso@r-0123456789abcdef.sheprd.invalid";
        let slots: Vec<_> = (0..5).filter_map(|_| budget.try_acquire(host, 5)).collect();
        assert_eq!(slots.len(), 5);
        // A 6th direct chat from another window is rejected, preserving a slot
        // for the multiplexer and reserved Quick/Bulk channels.
        assert!(budget.try_acquire(host, 5).is_none());
        // A different host has its own independent budget.
        let other = budget.try_acquire("penso@r-fedcba9876543210.sheprd.invalid", 5);
        assert!(other.is_some());
        drop(slots);
        // Dropping frees the slots immediately.
        assert!(budget.try_acquire(host, 5).is_some());
        drop(other);
    }

    #[test]
    fn socket_priority_and_attach_never_overwrite_newer_priority() {
        use super::{Closer, Socket};
        use sheprd_chat_protocol::{
            EndpointId,
            mux::{MAX_STREAMS, Mux, Priority},
        };
        use std::{
            sync::{Arc, Barrier},
            thread,
            time::Duration,
        };

        let (client, host) = (Mux::client(), Mux::host(MAX_STREAMS));
        let (from_client, to_host) = std::io::pipe().unwrap();
        let (from_host, to_client) = std::io::pipe().unwrap();
        for (mux, reader, writer) in [
            (client.clone(), from_host, to_host),
            (host.clone(), from_client, to_client),
        ] {
            let receiver = mux.clone();
            thread::spawn(move || receiver.receive_loop(reader));
            thread::spawn(move || mux.send_loop(writer));
        }
        client.wait_hello(Duration::from_secs(5)).unwrap();

        let endpoint: EndpointId = "0123456789abcdef0123456789abcdef".parse().unwrap();

        // Both directions (`Background -> High` and `High -> Background`) raced
        // against `Socket::attach` must always converge on the latest priority.
        for round in 0..64 {
            let (initial, updated) = if round % 2 == 0 {
                (Priority::Background, Priority::High)
            } else {
                (Priority::High, Priority::Background)
            };
            let stream = client.open_with_priority(&endpoint, initial).unwrap();
            let (_id, host_stream) = host.accept().unwrap();
            let socket = Arc::new(Socket::default());
            socket.set_priority(initial);

            let barrier = Arc::new(Barrier::new(2));
            let attach_socket = socket.clone();
            let attach_barrier = barrier.clone();
            let attach_closer = Closer::Stream(stream.clone());
            let attacher = thread::spawn(move || {
                attach_barrier.wait();
                attach_socket.attach(&attach_closer);
            });

            barrier.wait();
            socket.set_priority(updated);
            attacher.join().unwrap();

            assert_eq!(socket.priority(), updated);
            assert_eq!(
                stream.priority(),
                updated,
                "round {round}: stale attach overwrote concurrent set_priority"
            );
            stream.close();
            host_stream.close();
        }

        // Closing before attach must close the newly attached stream immediately.
        let mut stream = client
            .open_with_priority(&endpoint, Priority::Background)
            .unwrap();
        let (_id, host_stream) = host.accept().unwrap();
        let socket = Socket::default();
        socket.close();
        socket.attach(&Closer::Stream(stream.clone()));
        assert_eq!(std::io::Read::read(&mut stream, &mut [0u8; 1]).unwrap(), 0);
        host_stream.close();
        client.shutdown();
        host.shutdown();
    }
}
