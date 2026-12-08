//! Wire types for `rex.control.v1` (`/api/control`) and stream framing for
//! `rex.data.terminal.v1` (`/api/data`).
//!
//! Because `rex-server` is proprietary and evolves between beta releases, all
//! inbound records ignore unknown fields and keep raw payloads bounded.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sheprd_backend::{AgentStatus, ProgramState};

/// WebSocket subprotocol for `/api/control`.
pub const CONTROL_SUBPROTOCOL: &str = "rex.control.v1";
/// WebSocket subprotocol for `/api/data` terminal streams.
pub const DATA_TERMINAL_SUBPROTOCOL: &str = "rex.data.terminal.v1";
/// HTTP path for the JSON control WebSocket.
pub const CONTROL_PATH: &str = "/api/control";
/// HTTP path for the binary/VT data WebSocket.
pub const DATA_PATH: &str = "/api/data";
/// 8-byte magic header emitted by `libghostty` terminal snapshots on `/api/data`.
pub const GHOSTTY_SNAPSHOT_MAGIC: &[u8; 8] = b"GHOSTSNP";

/// Maximum control WebSocket frame accepted from a server.
pub const MAX_CONTROL_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum initial `GHOSTSNP` snapshot accepted from a server.
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
/// Maximum length of one `ESC _ rex1;<nonce>;<json> ESC \` APC control frame.
const MAX_APC_CONTROL_BYTES: usize = 64 * 1024;

/// Outbound JSON request over `rex.control.v1`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ControlRequest {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl ControlRequest {
    pub fn new(id: impl Into<String>, method: impl Into<String>, params: Value) -> Self {
        Self {
            kind: "request",
            id: id.into(),
            method: method.into(),
            params,
        }
    }
}

/// Server error payload inside a `rex.control.v1` response.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ServerError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
}

/// Inbound JSON frame over `rex.control.v1`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlFrame {
    Response {
        id: String,
        #[serde(default)]
        result: Option<Value>,
        #[serde(default)]
        error: Option<ServerError>,
    },
    Event {
        event: String,
        #[serde(default)]
        session_id: Option<String>,
        #[serde(default)]
        payload: Value,
    },
    Welcome {
        #[serde(default)]
        version: Option<String>,
    },
    #[serde(other)]
    Other,
}

/// Result of `data.connect`: authorizes a `/api/data` WebSocket stream.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct DataConnectTicket {
    pub ticket: String,
    #[serde(default)]
    pub reconnect_token: Option<String>,
    #[serde(default)]
    pub subprotocol: Option<String>,
}

/// Result of `session.list`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct SessionList {
    #[serde(default)]
    pub sessions: Vec<RexSession>,
}

/// One persistent Rex session (maps to a workspace group in Sheprd).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct RexSession {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub windows: Vec<RexWindow>,
    /// Flat fallback for servers or snapshots that return `blocks` directly.
    #[serde(default)]
    pub blocks: Vec<RexBlock>,
}

/// One tab/window inside a Rex session.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct RexWindow {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub layout: Option<RexLayoutNode>,
    #[serde(default)]
    pub blocks: Vec<RexBlock>,
}

/// Split orientation in Rex's window layout tree.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RexSplitDirection {
    #[serde(alias = "row", alias = "left", alias = "right")]
    Horizontal,
    #[serde(alias = "column", alias = "up", alias = "down")]
    Vertical,
}

/// Recursive binary layout tree node inside a Rex window.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RexLayoutNode {
    Split {
        direction: RexSplitDirection,
        #[serde(default = "default_ratio")]
        ratio: f32,
        first: Box<RexLayoutNode>,
        second: Box<RexLayoutNode>,
    },
    Block(Box<RexBlock>),
}

const fn default_ratio() -> f32 {
    0.5
}

/// One terminal pane/block inside a Rex session.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct RexBlock {
    pub id: String,
    #[serde(default)]
    pub flavor: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub exited: bool,
    #[serde(default)]
    pub status: Option<RexBlockStatus>,
}

/// Program status reported by Rex (mirrors OSC 7501 fields).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct RexBlockStatus {
    #[serde(default)]
    pub state: Option<ProgramState>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub msg: Option<String>,
    #[serde(default)]
    pub progress: Option<u8>,
}

impl RexBlockStatus {
    pub fn agent_status(&self) -> AgentStatus {
        self.state
            .map_or(AgentStatus::Unknown, ProgramState::to_agent_status)
    }
}

/// Parsed out-of-band `ESC _ rex1;<nonce>;<json> ESC \` control payload from
/// `/api/data`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DataControl {
    Resize {
        cols: u16,
        rows: u16,
    },
    ReconnectToken {
        token: String,
    },
    #[serde(other)]
    Other,
}

/// One item decoded from a `rex.data.terminal.v1` stream.
#[derive(Clone, Debug, PartialEq)]
pub enum DataChunk {
    /// Initial `libghostty` serialized terminal snapshot (`GHOSTSNP...`).
    Snapshot(Vec<u8>),
    /// Nonce-tagged APC control frame (`ESC _ rex1;<nonce>;<json> ESC \`).
    Control { nonce: String, control: DataControl },
    /// Live raw VT/PTY bytes ready for `sheprd_terminal::Emulator::feed`.
    Bytes(Vec<u8>),
}

/// Stateful incremental parser for `rex.data.terminal.v1` binary/text frames.
///
/// Separates an initial `GHOSTSNP` binary snapshot and nonce-tagged
/// `ESC _ rex1;<nonce>;<json> ESC \` APC control sequences from raw VT output,
/// surviving arbitrary chunk splits.
#[derive(Debug, Default)]
pub struct DataFrameParser {
    seen_first_frame: bool,
    state: ApcState,
    apc: Vec<u8>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ApcState {
    #[default]
    Ground,
    Escape,
    /// Matched `ESC _`, buffering to check `rex1;` prefix.
    ApcPrefix,
    /// Matched `ESC _ rex1;`, buffering until `ESC \`.
    RexControl,
    RexControlEscape,
}

const REX_APC_PREFIX: &[u8] = b"rex1;";

impl DataFrameParser {
    /// Feeds one WebSocket binary or text frame payload.
    pub fn feed_frame(&mut self, data: &[u8]) -> Vec<DataChunk> {
        let mut out = Vec::new();
        if !self.seen_first_frame {
            self.seen_first_frame = true;
            if data.starts_with(GHOSTTY_SNAPSHOT_MAGIC) {
                if data.len() <= MAX_SNAPSHOT_BYTES {
                    out.push(DataChunk::Snapshot(data.to_vec()));
                }
                return out;
            }
        }
        self.feed_stream_bytes(data, &mut out);
        out
    }

    fn feed_stream_bytes(&mut self, bytes: &[u8], out: &mut Vec<DataChunk>) {
        let mut plain = Vec::new();
        let mut idx = 0;
        while idx < bytes.len() {
            let b = bytes[idx];
            match self.state {
                ApcState::Ground => {
                    if b == 0x1b {
                        self.state = ApcState::Escape;
                    } else {
                        plain.push(b);
                    }
                }
                ApcState::Escape => {
                    if b == b'_' {
                        self.apc.clear();
                        self.state = ApcState::ApcPrefix;
                    } else {
                        plain.push(0x1b);
                        if b == 0x1b {
                            self.state = ApcState::Escape;
                        } else {
                            plain.push(b);
                            self.state = ApcState::Ground;
                        }
                    }
                }
                ApcState::ApcPrefix => {
                    self.apc.push(b);
                    if self.apc.len() == REX_APC_PREFIX.len() {
                        if self.apc.as_slice() == REX_APC_PREFIX {
                            self.apc.clear();
                            self.state = ApcState::RexControl;
                        } else {
                            // Not a `rex1;` APC (e.g. Kitty graphics `ESC _ G...`).
                            // Pass through intact to the terminal emulator.
                            plain.extend_from_slice(b"\x1b_");
                            plain.extend_from_slice(&self.apc);
                            self.apc.clear();
                            self.state = ApcState::Ground;
                        }
                    } else if !REX_APC_PREFIX.starts_with(&self.apc) {
                        plain.extend_from_slice(b"\x1b_");
                        plain.extend_from_slice(&self.apc);
                        self.apc.clear();
                        self.state = ApcState::Ground;
                    }
                }
                ApcState::RexControl => {
                    if b == 0x1b {
                        self.state = ApcState::RexControlEscape;
                    } else if self.apc.len() < MAX_APC_CONTROL_BYTES {
                        self.apc.push(b);
                    } else {
                        self.apc.clear();
                        self.state = ApcState::Ground;
                    }
                }
                ApcState::RexControlEscape => {
                    if b == b'\\' {
                        if !plain.is_empty() {
                            out.push(DataChunk::Bytes(std::mem::take(&mut plain)));
                        }
                        if let Some(chunk) = parse_rex_apc(&self.apc) {
                            out.push(chunk);
                        }
                        self.apc.clear();
                        self.state = ApcState::Ground;
                    } else {
                        // Unterminated control frame; drop it and re-process `b`
                        // after ESC in ground/escape state.
                        self.apc.clear();
                        self.state = ApcState::Escape;
                        continue;
                    }
                }
            }
            idx += 1;
        }
        if !plain.is_empty() {
            out.push(DataChunk::Bytes(plain));
        }
    }
}

fn parse_rex_apc(raw: &[u8]) -> Option<DataChunk> {
    let text = std::str::from_utf8(raw).ok()?;
    let (nonce, json) = text.split_once(';')?;
    if nonce.is_empty() || nonce.len() > 128 {
        return None;
    }
    let control: DataControl = serde_json::from_str(json).ok()?;
    Some(DataChunk::Control {
        nonce: nonce.to_owned(),
        control,
    })
}
