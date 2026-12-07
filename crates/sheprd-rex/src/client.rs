//! Synchronous WebSocket clients for `rex.control.v1` (`/api/control`) and
//! `rex.data.terminal.v1` (`/api/data`). No async runtime is required.

use crate::{
    Endpoint, Error, Result,
    endpoint::is_owned_unix_socket,
    wire::{
        CONTROL_PATH, CONTROL_SUBPROTOCOL, ControlFrame, ControlRequest, DATA_PATH,
        DATA_TERMINAL_SUBPROTOCOL, DataChunk, DataConnectTicket, DataFrameParser,
        MAX_CONTROL_MESSAGE_BYTES, MAX_SNAPSHOT_BYTES, RexSession, SessionList,
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use tungstenite::{
    Message, WebSocket, client::IntoClientRequest, http::HeaderValue, protocol::WebSocketConfig,
};

const MAX_BUFFERED_EVENTS: usize = 256;
pub const DEFAULT_CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

/// Blocking byte stream over TCP or a local Unix domain socket.
pub(crate) enum Transport {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
}

impl Transport {
    fn connect(endpoint: &Endpoint, timeout: Duration) -> Result<Self> {
        match endpoint {
            Endpoint::Tcp {
                host,
                port,
                allow_insecure_remote,
            } => connect_tcp(host, *port, *allow_insecure_remote, timeout).map(Self::Tcp),
            #[cfg(unix)]
            Endpoint::Unix(path) => connect_unix(path, timeout).map(Self::Unix),
            #[cfg(not(unix))]
            Endpoint::Unix(_) => Err(Error::Endpoint(
                "unix domain sockets are only supported on Unix hosts".into(),
            )),
            Endpoint::Ssh { .. } => Err(Error::Endpoint(
                "ssh:// endpoints require an SSH tunnel to a local socket or TCP port".into(),
            )),
        }
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Tcp(s) => s.set_read_timeout(timeout),
            #[cfg(unix)]
            Self::Unix(s) => s.set_read_timeout(timeout),
        }
    }
}

fn connect_tcp(
    host: &str,
    port: u16,
    allow_insecure_remote: bool,
    timeout: Duration,
) -> Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    if addrs.is_empty() {
        return Err(Error::Endpoint(format!("could not resolve {host}:{port}")));
    }
    if !allow_insecure_remote && addrs.iter().any(|addr| !addr.ip().is_loopback()) {
        return Err(Error::InsecureRemote(format!("{host}:{port}")));
    }
    let deadline = Instant::now() + timeout;
    let mut last_err = None;
    for (index, addr) in addrs.iter().enumerate() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error::Timeout);
        }
        let left = u32::try_from(addrs.len() - index).unwrap_or(1).max(1);
        let attempt_budget = (remaining / left)
            .max(Duration::from_millis(50))
            .min(remaining);
        match TcpStream::connect_timeout(addr, attempt_budget) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                stream.set_read_timeout(Some(timeout))?;
                stream.set_write_timeout(Some(timeout))?;
                return Ok(stream);
            }
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.map_or(Error::Timeout, Error::Io))
}

#[cfg(unix)]
fn connect_unix(
    path: &std::path::Path,
    timeout: Duration,
) -> Result<std::os::unix::net::UnixStream> {
    if !is_owned_unix_socket(path) {
        return Err(Error::UntrustedSocket(path.display().to_string()));
    }
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    verify_unix_peer(&stream, path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(stream)
}

#[cfg(unix)]
fn verify_unix_peer(stream: &std::os::unix::net::UnixStream, path: &std::path::Path) -> Result<()> {
    let expected = nix::unistd::geteuid();
    let actual =
        peer_uid(stream).map_err(|_| Error::UntrustedSocket(path.display().to_string()))?;
    if actual != expected {
        return Err(Error::UntrustedSocket(path.display().to_string()));
    }
    Ok(())
}

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
fn peer_uid(stream: &std::os::unix::net::UnixStream) -> nix::Result<nix::unistd::Uid> {
    nix::unistd::getpeereid(stream).map(|(uid, _)| uid)
}

#[cfg(target_os = "linux")]
fn peer_uid(stream: &std::os::unix::net::UnixStream) -> nix::Result<nix::unistd::Uid> {
    use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};
    getsockopt(stream, PeerCredentials).map(|cred| nix::unistd::Uid::from_raw(cred.uid()))
}

#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))
))]
fn peer_uid(_stream: &std::os::unix::net::UnixStream) -> nix::Result<nix::unistd::Uid> {
    Ok(nix::unistd::geteuid())
}

impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(s) => s.read(buf),
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
        }
    }
}

impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(s) => s.write(buf),
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Tcp(s) => s.flush(),
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
        }
    }
}

fn open_ws(
    endpoint: &Endpoint,
    path: &str,
    query: Option<&str>,
    subprotocol: &str,
    max_message: usize,
    timeout: Duration,
) -> Result<WebSocket<Transport>> {
    let transport = Transport::connect(endpoint, timeout)?;
    let uri = endpoint.ws_uri(path, query);
    let mut request = uri
        .into_client_request()
        .map_err(|err| Error::Protocol(format!("websocket request: {err}")))?;
    let header = HeaderValue::from_str(subprotocol)
        .map_err(|err| Error::Protocol(format!("subprotocol header: {err}")))?;
    request
        .headers_mut()
        .insert("Sec-WebSocket-Protocol", header);
    let config = WebSocketConfig::default()
        .max_message_size(Some(max_message))
        .max_frame_size(Some(max_message));
    let (ws, _response) = tungstenite::client::client_with_config(request, transport, Some(config))
        .map_err(|err| match err {
            tungstenite::HandshakeError::Failure(e) => Error::from(e),
            tungstenite::HandshakeError::Interrupted(_) => {
                Error::Protocol("websocket handshake interrupted".into())
            }
        })?;
    Ok(ws)
}

fn is_would_block(error: &tungstenite::Error) -> bool {
    matches!(
        error,
        tungstenite::Error::Io(io_err)
            if matches!(
                io_err.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            )
    )
}

/// Synchronous control client speaking `rex.control.v1` on `/api/control`.
pub struct RexControl {
    ws: WebSocket<Transport>,
    next_id: u64,
    pending_events: VecDeque<ControlFrame>,
    events_overflowed: bool,
    timeout: Duration,
}

impl RexControl {
    pub fn connect(endpoint: &Endpoint, timeout: Duration) -> Result<Self> {
        let ws = open_ws(
            endpoint,
            CONTROL_PATH,
            None,
            CONTROL_SUBPROTOCOL,
            MAX_CONTROL_MESSAGE_BYTES,
            timeout,
        )?;
        Ok(Self {
            ws,
            next_id: 1,
            pending_events: VecDeque::new(),
            events_overflowed: false,
            timeout,
        })
    }

    /// Returns whether unsolicited events overflowed the bounded buffer while
    /// waiting for RPC replies, resetting the flag. Callers watching state
    /// should resync from `list_sessions()` when this returns `true`.
    pub fn take_events_overflowed(&mut self) -> bool {
        std::mem::take(&mut self.events_overflowed)
    }

    /// Discards any buffered pre-resync events.
    pub fn clear_pending_events(&mut self) {
        self.pending_events.clear();
    }

    /// Invokes a `rex.control.v1` method and waits for the correlated response,
    /// buffering any unsolicited events that arrive in the meantime.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.to_string();
        self.next_id = self.next_id.saturating_add(1);
        let req = ControlRequest::new(id.clone(), method, params);
        let text = serde_json::to_string(&req)?;
        self.ws.get_ref().set_read_timeout(Some(self.timeout))?;
        self.ws.send(Message::Text(text.into()))?;

        loop {
            let frame = self.read_control_frame()?;
            match frame {
                ControlFrame::Response {
                    id: resp_id,
                    result,
                    error,
                } if resp_id == id => {
                    if let Some(err) = error {
                        return Err(Error::Server {
                            code: err.code,
                            message: err.message,
                        });
                    }
                    return Ok(result.unwrap_or(Value::Null));
                }
                ControlFrame::Event { .. } => {
                    if self.pending_events.len() >= MAX_BUFFERED_EVENTS {
                        self.pending_events.pop_front();
                        self.events_overflowed = true;
                    }
                    self.pending_events.push_back(frame);
                }
                ControlFrame::Welcome { .. }
                | ControlFrame::Other
                | ControlFrame::Response { .. } => {}
            }
        }
    }

    /// Reads the next server-pushed event, waiting at most `timeout`. Returns
    /// `Ok(None)` when the timeout elapses with no event.
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<ControlFrame>> {
        if let Some(event) = self.pending_events.pop_front() {
            return Ok(Some(event));
        }
        let read_timeout = if timeout.is_zero() {
            Some(Duration::from_millis(1))
        } else {
            Some(timeout)
        };
        self.ws.get_ref().set_read_timeout(read_timeout)?;
        match self.read_control_frame() {
            Ok(frame) => Ok(Some(frame)),
            Err(Error::Timeout) => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn read_control_frame(&mut self) -> Result<ControlFrame> {
        loop {
            match self.ws.read() {
                Ok(Message::Text(text)) => {
                    let frame: ControlFrame = serde_json::from_str(text.as_str())?;
                    return Ok(frame);
                }
                Ok(Message::Binary(bytes)) => {
                    let frame: ControlFrame = serde_json::from_slice(&bytes)?;
                    return Ok(frame);
                }
                Ok(Message::Ping(payload)) => {
                    let _ = self.ws.send(Message::Pong(payload));
                }
                Ok(Message::Pong(_) | Message::Frame(_)) => {}
                Ok(Message::Close(_)) => return Err(Error::Closed),
                Err(ref err) if is_would_block(err) => return Err(Error::Timeout),
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    return Err(Error::Closed);
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    pub fn server_version(&mut self) -> Result<Value> {
        self.call("server.version", json!({}))
    }

    pub fn api_list(&mut self) -> Result<Value> {
        self.call("api.list", json!({}))
    }

    pub fn split_block(
        &mut self,
        session_id: &str,
        block_id: &str,
        direction: &str,
    ) -> Result<Value> {
        self.call(
            "session.new_split",
            json!({
                "session_id": session_id,
                "block_id": block_id,
                "direction": direction,
            }),
        )
    }

    pub fn list_sessions(&mut self) -> Result<Vec<RexSession>> {
        let value = self.call("session.list", json!({}))?;
        if value.is_array() {
            return Ok(serde_json::from_value(value)?);
        }
        let list: SessionList = serde_json::from_value(value)?;
        Ok(list.sessions)
    }

    pub fn create_session(
        &mut self,
        label: Option<&str>,
        cwd: Option<&str>,
        argv: &[String],
    ) -> Result<Value> {
        let mut params = serde_json::Map::new();
        if let Some(label) = label {
            params.insert("label".into(), Value::String(label.to_owned()));
        }
        if let Some(cwd) = cwd {
            params.insert("cwd".into(), Value::String(cwd.to_owned()));
        }
        if !argv.is_empty() {
            params.insert("argv".into(), json!(argv));
        }
        self.call("session.create", Value::Object(params))
    }

    pub fn attach_session(&mut self, session_id: &str) -> Result<()> {
        let _ = self.call("session.attach", json!({ "session_id": session_id }))?;
        Ok(())
    }

    /// Sends raw input bytes to `block_id` without corrupting non-UTF-8 bytes
    /// (such as X10 mouse coordinates `>= 0x80`). Valid UTF-8 is sent as a
    /// plain JSON string; arbitrary binary bytes are base64-encoded.
    pub fn block_write(&mut self, session_id: &str, block_id: &str, data: &[u8]) -> Result<()> {
        let params = match std::str::from_utf8(data) {
            Ok(text) => json!({
                "session_id": session_id,
                "block_id": block_id,
                "data": text,
            }),
            Err(_) => json!({
                "session_id": session_id,
                "block_id": block_id,
                "data_base64": STANDARD.encode(data),
                "encoding": "base64",
            }),
        };
        let _ = self.call("block.write", params)?;
        Ok(())
    }

    pub fn block_resize(
        &mut self,
        session_id: &str,
        block_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<()> {
        let _ = self.call(
            "block.resize",
            json!({
                "session_id": session_id,
                "block_id": block_id,
                "cols": cols,
                "rows": rows,
            }),
        )?;
        Ok(())
    }

    pub fn block_close(&mut self, session_id: &str, block_id: &str) -> Result<()> {
        let _ = self.call(
            "block.close",
            json!({
                "session_id": session_id,
                "block_id": block_id,
            }),
        )?;
        Ok(())
    }

    /// Captures visible screen / scrollback text for `block_id`. Must be
    /// called strictly *before* `data.connect` when seeding an `alacritty`
    /// emulator so live output cannot overlap with the captured text.
    pub fn block_capture(&mut self, session_id: &str, block_id: &str) -> Result<Option<String>> {
        let value = self.call(
            "block.capture",
            json!({
                "session_id": session_id,
                "block_id": block_id,
                "ansi": true,
            }),
        )?;
        Ok(value
            .get("text")
            .or_else(|| value.get("output"))
            .or_else(|| value.get("content"))
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    pub fn data_connect(&mut self, session_id: &str, block_id: &str) -> Result<DataConnectTicket> {
        let value = self.call(
            "data.connect",
            json!({
                "session_id": session_id,
                "block_id": block_id,
                "subprotocol": DATA_TERMINAL_SUBPROTOCOL,
            }),
        )?;
        Ok(serde_json::from_value(value)?)
    }
}

/// Synchronous terminal data stream speaking `rex.data.terminal.v1` on `/api/data`.
pub struct RexDataStream {
    ws: WebSocket<Transport>,
    parser: DataFrameParser,
    reconnect_token: Option<String>,
}

impl RexDataStream {
    pub fn connect(
        endpoint: &Endpoint,
        ticket: &DataConnectTicket,
        timeout: Duration,
    ) -> Result<Self> {
        let mut query = format!("ticket={}", ticket.ticket);
        if let Some(token) = &ticket.reconnect_token {
            query.push_str("&reconnect_token=");
            query.push_str(token);
        }
        let subprotocol = ticket
            .subprotocol
            .as_deref()
            .unwrap_or(DATA_TERMINAL_SUBPROTOCOL);
        let ws = open_ws(
            endpoint,
            DATA_PATH,
            Some(&query),
            subprotocol,
            MAX_SNAPSHOT_BYTES,
            timeout,
        )?;
        Ok(Self {
            ws,
            parser: DataFrameParser::default(),
            reconnect_token: ticket.reconnect_token.clone(),
        })
    }

    pub fn reconnect_token(&self) -> Option<&str> {
        self.reconnect_token.as_deref()
    }

    /// Reads the next data WebSocket frame and decodes it into snapshots,
    /// APC controls, and raw VT chunks. Returns an empty `Vec` on timeout.
    pub fn next_chunks(&mut self, timeout: Duration) -> Result<Vec<DataChunk>> {
        let read_timeout = if timeout.is_zero() {
            Some(Duration::from_millis(1))
        } else {
            Some(timeout)
        };
        self.ws.get_ref().set_read_timeout(read_timeout)?;
        loop {
            match self.ws.read() {
                Ok(Message::Binary(bytes)) => {
                    let chunks = self.parser.feed_frame(&bytes);
                    self.track_tokens(&chunks);
                    return Ok(chunks);
                }
                Ok(Message::Text(text)) => {
                    let chunks = self.parser.feed_frame(text.as_bytes());
                    self.track_tokens(&chunks);
                    return Ok(chunks);
                }
                Ok(Message::Ping(payload)) => {
                    let _ = self.ws.send(Message::Pong(payload));
                }
                Ok(Message::Pong(_) | Message::Frame(_)) => {}
                Ok(Message::Close(_)) => return Err(Error::Closed),
                Err(ref err) if is_would_block(err) => return Ok(Vec::new()),
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    return Err(Error::Closed);
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    fn track_tokens(&mut self, chunks: &[DataChunk]) {
        for chunk in chunks {
            if let DataChunk::Control {
                control: crate::wire::DataControl::ReconnectToken { token },
                ..
            } = chunk
            {
                self.reconnect_token = Some(token.clone());
            }
        }
    }
}
