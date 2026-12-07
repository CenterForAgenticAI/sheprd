//! Synchronous WebSocket clients for `rex.control.v1` (`/api/control`) and
//! `rex.data.terminal.v1` (`/api/data`). No async runtime is required.

use crate::{
    Endpoint, Error, Result,
    wire::{
        CONTROL_PATH, CONTROL_SUBPROTOCOL, ControlFrame, ControlRequest, DATA_PATH,
        DATA_TERMINAL_SUBPROTOCOL, DataChunk, DataConnectTicket, DataFrameParser,
        MAX_CONTROL_MESSAGE_BYTES, MAX_SNAPSHOT_BYTES, RexSession, SessionList,
    },
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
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
            Endpoint::Tcp { host, port } => {
                let mut addrs = (host.as_str(), *port).to_socket_addrs()?;
                let addr = addrs
                    .next()
                    .ok_or_else(|| Error::Endpoint(format!("could not resolve {host}:{port}")))?;
                let stream = TcpStream::connect_timeout(&addr, timeout)?;
                let _ = stream.set_nodelay(true);
                stream.set_read_timeout(Some(timeout))?;
                stream.set_write_timeout(Some(timeout))?;
                Ok(Self::Tcp(stream))
            }
            #[cfg(unix)]
            Endpoint::Unix(path) => {
                let stream = std::os::unix::net::UnixStream::connect(path)?;
                stream.set_read_timeout(Some(timeout))?;
                stream.set_write_timeout(Some(timeout))?;
                Ok(Self::Unix(stream))
            }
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
            timeout,
        })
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

    pub fn block_write(&mut self, session_id: &str, block_id: &str, data: &[u8]) -> Result<()> {
        let text = String::from_utf8_lossy(data);
        let _ = self.call(
            "block.write",
            json!({
                "session_id": session_id,
                "block_id": block_id,
                "data": text,
            }),
        )?;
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

    /// Captures visible screen / scrollback text for `block_id`, used as a
    /// fallback to hydrate `alacritty_terminal` when attaching to an existing
    /// Rex block whose initial `GHOSTSNP` binary snapshot is skipped.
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
