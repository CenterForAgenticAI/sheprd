//! The channel behind `herdr-gpui <command>`: a Unix socket, or a named
//! pipe on Windows. A worker accepts connections and serves each on a
//! thread of its own, up to a bound: it reads one bounded request, hands it
//! to the UI through a bounded queue, and writes back the answer the UI
//! gives it. A feedback request may wait minutes for the user, so
//! connections cannot share one thread.
#[cfg(windows)]
mod pipe;
#[cfg(unix)]
mod unix;

use crate::protocol::{ErrorCode, FeedbackRequest, MAX_MESSAGE, Request, Response};
#[cfg(windows)]
use pipe as transport;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};
use transport::Connection;
#[cfg(unix)]
use unix as transport;

const IO_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a caller waits for the UI, which may be busy or have no window.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// One queue slot per connection absorbs a burst between UI ticks. Cancelled
/// requests and returned feedback can still occupy slots until the next tick.
const CONNECTIONS: usize = 8;
const QUEUE: usize = CONNECTIONS;
/// Even if workers refill the queue during a drain, yield to the UI.
const EVENTS_PER_TICK: usize = 4;

/// Where this user's app listens, given its state directory.
pub fn address(state: &Path) -> crate::Result<PathBuf> {
    transport::address(state)
}

/// How long the UI may take to answer `request`: one that waits for the
/// user, a page, or an event on purpose gets as long as it asked for.
fn answer_timeout(request: &Request) -> Duration {
    ANSWER_TIMEOUT + Duration::from_secs(request.wait_seconds())
}

/// A request waiting for the UI's answer.
pub struct Incoming {
    pub request: Request,
    reply: Arc<Mutex<Reply>>,
}

struct Reply {
    received: Instant,
    live: bool,
    deadline: Option<Instant>,
    sender: SyncSender<Response>,
}

impl Reply {
    fn is_live(&self) -> bool {
        self.live && self.deadline.is_none_or(|until| Instant::now() < until)
    }
}

pub enum Event {
    Request(Incoming),
    Undelivered {
        request: FeedbackRequest,
        text: String,
    },
}

/// The answer to a request that came another way than this socket. Dropping
/// it is the caller hanging up.
pub struct Answer {
    reply: Arc<Mutex<Reply>>,
    receiver: Receiver<Response>,
}

impl Answer {
    /// The answer, once there is one.
    pub fn poll(&self) -> Option<Response> {
        self.receiver.try_recv().ok()
    }
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Answer").finish_non_exhaustive()
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        self.reply
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .live = false;
    }
}

impl Incoming {
    /// A request another transport carried, served as one from the socket,
    /// and where its answer arrives.
    pub fn relayed(request: Request) -> (Self, Answer) {
        let (sender, receiver) = mpsc::sync_channel(1);
        let reply = Arc::new(Mutex::new(Reply {
            live: true,
            sender,
            received: Instant::now(),
            deadline: None,
        }));
        let answer = Answer {
            reply: reply.clone(),
            receiver,
        };
        (Self { request, reply }, answer)
    }

    /// Includes time queued behind other UI work in the caller's wait budget.
    pub fn received_at(&self) -> Instant {
        self.reply
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .received
    }

    pub fn respond(self, response: Response) {
        let _ = self.try_respond(response);
    }

    /// Check for a disconnected caller at the point a parked task commits
    /// its side effect, without transferring ownership of the response.
    pub fn liveness(&self) -> impl Fn() -> bool + use<> {
        let reply = self.reply.clone();
        move || {
            reply
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .live
        }
    }

    pub fn is_live(&self) -> bool {
        self.reply
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_live()
    }

    /// Return ownership if the worker stopped waiting, so notes can be kept.
    pub fn try_respond(self, response: Response) -> Result<(), Response> {
        let reply = self
            .reply
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !reply.is_live() {
            return Err(response);
        }
        reply
            .sender
            .try_send(response)
            .map_err(|error| match error {
                TrySendError::Full(response) | TrySendError::Disconnected(response) => response,
            })
    }
}

pub struct Server {
    path: PathBuf,
    requests: Receiver<Event>,
}

impl Server {
    /// Listens at `path`. Another live server keeps it and this one does
    /// not start.
    pub fn bind(path: &Path) -> crate::Result<Self> {
        let listener = transport::Listener::bind(path)?;
        let (sender, requests) = mpsc::sync_channel(QUEUE);
        // The worker blocks in accept for the life of the process. Nothing
        // joins it: the UI must never wait on it, and exit reclaims it.
        thread::Builder::new()
            .name("control-socket".into())
            .spawn(move || {
                let open = Arc::new(AtomicUsize::new(0));
                let waiting = Arc::new(AtomicUsize::new(0));
                loop {
                    let mut stream = match listener.accept() {
                        Ok(stream) => stream,
                        Err(error) => {
                            tracing::debug!(%error, "Control accept failed");
                            // A failure that repeats, such as a pipe instance
                            // that cannot be made, must not spin this thread.
                            thread::sleep(Duration::from_millis(100));
                            continue;
                        }
                    };
                    if let Err(error) = stream.prepare(IO_TIMEOUT) {
                        tracing::debug!(%error, "Control connection setup failed");
                        continue;
                    }
                    if open.fetch_add(1, Ordering::AcqRel) >= CONNECTIONS {
                        open.fetch_sub(1, Ordering::AcqRel);
                        refuse(&stream);
                        continue;
                    }
                    let (queue, done) = (sender.clone(), open.clone());
                    let waiting = waiting.clone();
                    let spawned = thread::Builder::new()
                        .name("control-connection".into())
                        .spawn(move || {
                            serve(&stream, &queue, &waiting);
                            done.fetch_sub(1, Ordering::AcqRel);
                        });
                    if let Err(error) = spawned {
                        tracing::debug!(%error, "Control connection thread failed");
                        open.fetch_sub(1, Ordering::AcqRel);
                    }
                }
            })?;
        Ok(Self {
            path: path.to_owned(),
            requests,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// One bounded batch of pending events.
    pub fn drain(&self) -> impl Iterator<Item = Event> + '_ {
        self.requests.try_iter().take(EVENTS_PER_TICK)
    }

    /// The next request, waiting up to five seconds: for tests that play
    /// the UI.
    #[cfg(any(test, feature = "test-support"))]
    pub fn next(&self) -> Option<Incoming> {
        match self.requests.recv_timeout(Duration::from_secs(5)).ok()? {
            Event::Request(incoming) => Some(incoming),
            Event::Undelivered { .. } => None,
        }
    }
}

/// Cleans up after the server at `path` when the app quits.
pub fn release(path: &Path) {
    transport::release(path);
}

/// Reads one line of at most `MAX_MESSAGE` bytes, without its newline.
fn read_line(reader: impl Read) -> crate::Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(reader.take(MAX_MESSAGE as u64 + 1)).read_until(b'\n', &mut line)?;
    if line.last() == Some(&b'\n') {
        line.pop();
    } else if line.len() > MAX_MESSAGE {
        return Err(crate::Error::MessageSize { limit: MAX_MESSAGE });
    }
    Ok(line)
}

fn write_line(mut writer: impl Write, message: &impl serde::Serialize) -> crate::Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

fn answer(request: Request, queue: &SyncSender<Event>, stream: &Connection) -> Response {
    let received = Instant::now();
    let until = received + answer_timeout(&request);
    let is_lock = matches!(request, Request::Lock(_));
    let (sender, answer) = mpsc::sync_channel(1);
    let reply = Arc::new(Mutex::new(Reply {
        live: true,
        sender,
        received,
        deadline: Some(until),
    }));
    match queue.try_send(Event::Request(Incoming {
        request,
        reply: reply.clone(),
    })) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            return Response::error(ErrorCode::Busy, "Sheprd control queue is full");
        }
        Err(TrySendError::Disconnected(_)) => {
            return Response::error(ErrorCode::NoWindow, "Sheprd is shutting down");
        }
    }
    loop {
        if let Ok(response) = answer.recv_timeout(Duration::from_millis(50)) {
            return response;
        }
        if Instant::now() >= until || stream.peer_closed() {
            // No I/O under this lock. Serialize cancellation with try_respond,
            // retaining a response that raced the disconnect instead of dropping it.
            let mut reply = reply
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            reply.live = false;
            drop(reply);
            return answer.try_recv().unwrap_or_else(|_| {
                if is_lock && Instant::now() >= until {
                    tracing::warn!(
                        elapsed_ms = received.elapsed().as_millis() as u64,
                        "Control lock request timed out"
                    );
                }
                Response::error(ErrorCode::Timeout, "Sheprd did not answer in time")
            });
        }
    }
}

/// Answers a connection over the bound without reading it.
fn refuse(stream: &Connection) {
    let busy = Response::error(ErrorCode::Busy, "Sheprd control connection limit reached");
    if let Err(error) = write_line(stream, &busy) {
        tracing::debug!(%error, "Control refusal failed");
    }
}

/// Even zero-wait requests can park during path resolution or other UI work.
/// Limit outstanding answers so a release-all can bypass the backlog. It is
/// the one lock mutation that never needs asynchronous path resolution.
fn dispatch(
    request: &Request,
    queue: &SyncSender<Event>,
    stream: &Connection,
    waiting: &AtomicUsize,
) -> Response {
    use crate::protocol::locks::LockOp;
    let limit = match request {
        Request::Lock(call) if matches!(call.op, LockOp::Release { all: true, .. }) => {
            return answer(request.clone(), queue, stream);
        }
        Request::Lock(_) => CONNECTIONS - 1,
        _ if request.wait_seconds() > 0 => CONNECTIONS - 2,
        _ => CONNECTIONS - 1,
    };
    if waiting
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < limit).then_some(n + 1)
        })
        .is_err()
    {
        return Response::error(ErrorCode::Busy, "Sheprd control wait limit reached");
    }
    let response = answer(request.clone(), queue, stream);
    waiting.fetch_sub(1, Ordering::Relaxed);
    response
}

/// Serves one request on a connection whose timeouts are already set.
fn serve(stream: &Connection, queue: &SyncSender<Event>, waiting: &AtomicUsize) {
    let request = read_line(stream).and_then(|line| Ok(serde_json::from_slice::<Request>(&line)?));
    let (request, response) = match request {
        Ok(request) => {
            if let Err(error) = stream.watch(true) {
                tracing::debug!(%error, "Control disconnect monitoring failed");
                return;
            }
            let response = dispatch(&request, queue, stream, waiting);
            (Some(request), response)
        }
        Err(error) => (
            None,
            Response::error(ErrorCode::InvalidRequest, error.to_string()),
        ),
    };
    finish_response(stream, queue, request, response);
}

/// Whether an answer fits the bound the caller reads with, newline included.
fn fits(response: &Response) -> bool {
    serde_json::to_vec(response).is_ok_and(|bytes| bytes.len() < MAX_MESSAGE)
}

fn finish_response(
    stream: &Connection,
    queue: &SyncSender<Event>,
    request: Option<Request>,
    response: Response,
) {
    // A feature that would send more is refused here rather than cut off
    // mid-line. Notes that cannot go out are kept again, as on any failed write.
    let response = if fits(&response) {
        response
    } else {
        if let (Some(Request::Feedback(request)), Response::Feedback { text: Some(text) }) =
            (&request, response)
        {
            let _ = queue.send(Event::Undelivered {
                request: request.clone(),
                text,
            });
        }
        tracing::warn!("Control answer over {MAX_MESSAGE} bytes refused");
        Response::error(
            ErrorCode::Failed,
            format!("Sheprd's answer is larger than {MAX_MESSAGE} bytes"),
        )
    };
    let written = stream
        .watch(false)
        .map_err(crate::Error::from)
        .and_then(|()| write_line(stream, &response));
    if let Err(error) = written {
        tracing::debug!(%error, "Control response failed");
        if let (Some(Request::Feedback(request)), Response::Feedback { text: Some(text) }) =
            (request, response)
        {
            // Bounded backpressure is safe here, off the UI thread. The queue
            // and connection limits also bound notes awaiting their return.
            let _ = queue.send(Event::Undelivered { request, text });
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Timed out reading Sheprd’s control response (outcome unknown): {0}")]
struct ResponseTimeout(#[source] std::io::Error);

/// Unix reports a blocking socket's read timeout as WouldBlock. Keep
/// the OS error and distinguish a missing answer from a server refusal.
fn response_error(error: crate::Error) -> crate::Error {
    use std::io::{Error, ErrorKind};
    match error {
        crate::Error::Io(source)
            if matches!(source.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
        {
            Error::new(ErrorKind::TimedOut, ResponseTimeout(source)).into()
        }
        other => other,
    }
}

/// Check and list report contention as data. Release-all only touches the
/// caller's own locks. For these operations Busy means admission failed.
/// Never retry a transport error, an ownership refusal or a timed-out call.
pub fn call(path: &Path, request: &Request) -> crate::Result<Response> {
    use crate::protocol::locks::LockOp;
    let mut response = call_once(path, request)?;
    if let Request::Lock(call) = request
        && matches!(
            call.op,
            LockOp::Check { .. } | LockOp::List { .. } | LockOp::Release { all: true, .. }
        )
    {
        for millis in [50, 100, 200] {
            if !matches!(
                response,
                Response::Error {
                    code: ErrorCode::Busy,
                    ..
                }
            ) {
                break;
            }
            thread::sleep(Duration::from_millis(
                millis + u64::from(std::process::id() % 50),
            ));
            response = call_once(path, request)?;
        }
    }
    Ok(response)
}

fn call_once(path: &Path, request: &Request) -> crate::Result<Response> {
    // The server waits this long for the UI before answering.
    let stream = transport::connect(path, IO_TIMEOUT, answer_timeout(request) + IO_TIMEOUT)?;
    exchange(&stream, request)
}

fn exchange(stream: &Connection, request: &Request) -> crate::Result<Response> {
    if let Err(error) = write_line(stream, request) {
        // At the connection cap refuse() writes Busy and closes without
        // reading. Unix can report EPIPE before we read that buffered reply.
        // Accept only an explicit refusal, never infer one from a failed send.
        #[cfg(unix)]
        if matches!(&error, crate::Error::Io(e) if e.kind() == std::io::ErrorKind::BrokenPipe)
            && stream.watch(true).is_ok()
            && let Ok(line) = read_line(stream)
            && let Ok(
                busy @ Response::Error {
                    code: ErrorCode::Busy,
                    ..
                },
            ) = serde_json::from_slice(&line)
        {
            return Ok(busy);
        }
        return Err(error);
    }
    let line = read_line(stream).map_err(response_error)?;
    if line.is_empty() {
        return Err(crate::Error::NoResponse);
    }
    Ok(serde_json::from_slice(&line)?)
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "test-support"))]
pub use test_support::address as test_address;
