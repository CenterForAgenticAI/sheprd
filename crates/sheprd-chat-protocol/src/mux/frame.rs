//! The multiplexer's frames: a kind byte, the stream id and the payload
//! length as little-endian `u32`s, then the payload. Decoding is strict:
//! an unknown kind, a wrong payload size, or a stream id where none belongs
//! is an error, never skipped.

use std::io::{self, Read, Write};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};

use super::{Error, MAGIC, MAX_DATA, Result, VERSION, VERSION_V1};
use crate::EndpointId;

/// A stream's number, chosen by the client: nonzero and rising, never
/// reused within one connection. Zero names the connection itself.
pub type StreamId = u32;

const HELLO: u8 = 1;
const OPEN: u8 = 2;
const DATA: u8 = 3;
const CREDIT: u8 = 4;
const CLOSE: u8 = 5;
pub(super) const SET_PRIORITY: u8 = 6;
pub(super) const DATA_COMPRESSED: u8 = 7;

const HEADER: usize = 9;
const HELLO_V1_LEN: usize = MAGIC.len() + 8;
const HELLO_V2_LEN: usize = MAGIC.len() + 12;
/// An endpoint id's length on the wire: its 32 hexadecimal digits.
const ENDPOINT_LEN: usize = 32;
/// Payloads smaller than this are sent uncompressed to avoid overhead.
const COMPRESS_MIN_BYTES: usize = 256;

/// Capability flags negotiated in a v2 [`Hello`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Features(u32);

impl Features {
    /// No optional v2 features (v1 compatibility mode).
    pub const NONE: Self = Self(0);
    /// Supports `SetPriority` frames and priority lane scheduling.
    pub const PRIORITY: Self = Self(1 << 0);
    /// Supports deflate-compressed `DataCompressed` frames.
    pub const COMPRESSION: Self = Self(1 << 1);
    /// Every capability supported by this version.
    pub const ALL: Self = Self(Self::PRIORITY.0 | Self::COMPRESSION.0);

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Scheduling priority of a multiplexed stream.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub enum Priority {
    /// Focused or on-screen chat stream: preempts queued background data.
    High,
    /// Off-screen or background host chat stream.
    #[default]
    Background,
}

impl Priority {
    fn byte(self) -> u8 {
        match self {
            Self::Background => 0,
            Self::High => 1,
        }
    }

    fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0 => Self::Background,
            1 => Self::High,
            _ => return None,
        })
    }
}

/// The host's greeting, its first frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Hello {
    pub version: u32,
    /// Streams the host carries at once.
    pub max_streams: u32,
    /// Capabilities advertised by the host (`Features::NONE` for v1).
    pub features: Features,
}

/// Why a side closed a stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseReason {
    /// The connection behind it ended, or its reader is done.
    Ended,
    /// The host could not reach the chat endpoint.
    Unreachable,
    /// The host already carries as many streams as it may.
    Limit,
}

impl CloseReason {
    fn byte(self) -> u8 {
        match self {
            Self::Ended => 0,
            Self::Unreachable => 1,
            Self::Limit => 2,
        }
    }

    fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0 => Self::Ended,
            1 => Self::Unreachable,
            2 => Self::Limit,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Frame {
    Hello(Hello),
    /// Client to host: connect `stream` to the chat at `endpoint`.
    Open {
        stream: StreamId,
        endpoint: EndpointId,
    },
    /// Uncompressed payload: at most [`MAX_DATA`] bytes, never empty.
    Data {
        stream: StreamId,
        bytes: Vec<u8>,
    },
    /// Deflate-compressed payload (v2 with [`Features::COMPRESSION`]):
    /// compressed and decompressed sizes are each in `1..=MAX_DATA`.
    DataCompressed {
        stream: StreamId,
        bytes: Vec<u8>,
    },
    /// The receiver consumed `bytes` more, so the sender may send them.
    Credit {
        stream: StreamId,
        bytes: u32,
    },
    /// The sender sends no more and reads no more on `stream`.
    Close {
        stream: StreamId,
        reason: CloseReason,
    },
    /// Client to host (v2 with [`Features::PRIORITY`]): set `stream`'s
    /// scheduling priority on the host's outbound queue.
    SetPriority {
        stream: StreamId,
        priority: Priority,
    },
}

impl Frame {
    /// The host's v2 greeting with all supported capabilities.
    pub fn hello(max_streams: usize) -> Self {
        Self::hello_with(VERSION, max_streams, Features::ALL)
    }

    /// A v1-compatible greeting for older clients (16-byte payload, no features).
    pub fn hello_v1(max_streams: usize) -> Self {
        Self::hello_with(VERSION_V1, max_streams, Features::NONE)
    }

    /// A greeting with explicit protocol `version` and `features`.
    pub fn hello_with(version: u32, max_streams: usize, features: Features) -> Self {
        Self::Hello(Hello {
            version,
            max_streams: u32::try_from(max_streams).unwrap_or(u32::MAX),
            features: if version == VERSION_V1 {
                Features::NONE
            } else {
                features
            },
        })
    }

    fn kind(&self) -> u8 {
        match self {
            Self::Hello(_) => HELLO,
            Self::Open { .. } => OPEN,
            Self::Data { .. } => DATA,
            Self::DataCompressed { .. } => DATA_COMPRESSED,
            Self::Credit { .. } => CREDIT,
            Self::Close { .. } => CLOSE,
            Self::SetPriority { .. } => SET_PRIORITY,
        }
    }

    fn stream(&self) -> StreamId {
        match self {
            Self::Hello(_) => 0,
            Self::Open { stream, .. }
            | Self::Data { stream, .. }
            | Self::DataCompressed { stream, .. }
            | Self::Credit { stream, .. }
            | Self::Close { stream, .. }
            | Self::SetPriority { stream, .. } => *stream,
        }
    }

    /// Appends the frame's bytes to `out`. Data longer than [`MAX_DATA`] is
    /// an error, so no peer is sent what it must refuse.
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        let start = out.len();
        out.push(self.kind());
        out.extend_from_slice(&self.stream().to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        match self {
            Self::Hello(hello) => {
                out.extend_from_slice(&MAGIC);
                out.extend_from_slice(&hello.version.to_le_bytes());
                out.extend_from_slice(&hello.max_streams.to_le_bytes());
                if hello.version >= VERSION {
                    out.extend_from_slice(&hello.features.bits().to_le_bytes());
                }
            }
            Self::Open { endpoint, .. } => out.extend_from_slice(endpoint.as_str().as_bytes()),
            Self::Data { bytes, .. } | Self::DataCompressed { bytes, .. } => {
                if bytes.is_empty() || bytes.len() > MAX_DATA {
                    out.truncate(start);
                    return Err(Error::TooLarge(bytes.len()));
                }
                out.extend_from_slice(bytes);
            }
            Self::Credit { bytes, .. } => out.extend_from_slice(&bytes.to_le_bytes()),
            Self::Close { reason, .. } => out.push(reason.byte()),
            Self::SetPriority { priority, .. } => out.push(priority.byte()),
        }
        let len = out.len() - start - HEADER;
        let prefix = u32::try_from(len).map_err(|_| Error::TooLarge(len))?;
        out[start + 5..start + HEADER].copy_from_slice(&prefix.to_le_bytes());
        Ok(())
    }

    pub fn write_to(&self, writer: &mut impl Write) -> Result<()> {
        let mut bytes = Vec::new();
        self.encode(&mut bytes)?;
        Ok(writer.write_all(&bytes)?)
    }

    /// Reads one frame, or `None` when the peer closed between frames. A
    /// stream that ends inside a frame is an error.
    pub fn read_from(reader: &mut impl Read) -> Result<Option<Self>> {
        let mut header = [0; HEADER];
        let mut filled = 0;
        while filled < HEADER {
            match reader.read(&mut header[filled..]) {
                Ok(0) if filled == 0 => return Ok(None),
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
                Ok(read) => filled += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        let kind = header[0];
        let stream = u32::from_le_bytes([header[1], header[2], header[3], header[4]]);
        let len = u32::from_le_bytes([header[5], header[6], header[7], header[8]]) as usize;
        if len > MAX_DATA {
            return Err(Error::TooLarge(len));
        }
        let valid_len = match kind {
            HELLO => len == HELLO_V1_LEN || len == HELLO_V2_LEN,
            OPEN => len == ENDPOINT_LEN,
            DATA | DATA_COMPRESSED => len > 0,
            CREDIT => len == 4,
            CLOSE | SET_PRIORITY => len == 1,
            _ => return Err(Error::UnknownKind(kind)),
        };
        let malformed = Error::Malformed(kind);
        if !valid_len || ((kind == HELLO) != (stream == 0)) {
            return Err(malformed);
        }
        let mut payload = vec![0; len];
        reader.read_exact(&mut payload)?;
        let word = |at: usize| {
            payload
                .get(at..at + 4)
                .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
                .map(u32::from_le_bytes)
        };
        Ok(Some(match kind {
            HELLO => {
                if payload.get(..MAGIC.len()) != Some(&MAGIC[..]) {
                    return Err(Error::NotMultiplexer);
                }
                let (Some(version), Some(max_streams)) = (word(MAGIC.len()), word(MAGIC.len() + 4))
                else {
                    return Err(malformed);
                };
                let features = if len == HELLO_V2_LEN {
                    if version < VERSION {
                        return Err(malformed);
                    }
                    Features::from_bits(word(MAGIC.len() + 8).ok_or(malformed)?)
                } else {
                    Features::NONE
                };
                Self::Hello(Hello {
                    version,
                    max_streams,
                    features,
                })
            }
            OPEN => {
                let endpoint = std::str::from_utf8(&payload)
                    .ok()
                    .and_then(|text| text.parse().ok())
                    .ok_or(malformed)?;
                Self::Open { stream, endpoint }
            }
            DATA => Self::Data {
                stream,
                bytes: payload,
            },
            DATA_COMPRESSED => Self::DataCompressed {
                stream,
                bytes: payload,
            },
            CREDIT => match word(0) {
                Some(bytes) if bytes > 0 => Self::Credit { stream, bytes },
                _ => return Err(malformed),
            },
            CLOSE => match payload.first().copied().and_then(CloseReason::from_byte) {
                Some(reason) => Self::Close { stream, reason },
                None => return Err(malformed),
            },
            SET_PRIORITY => match payload.first().copied().and_then(Priority::from_byte) {
                Some(priority) => Self::SetPriority { stream, priority },
                None => return Err(malformed),
            },
            _ => return Err(Error::UnknownKind(kind)),
        }))
    }
}

/// Deflate-compresses `raw` when it meets [`COMPRESS_MIN_BYTES`] and the
/// compressed output is strictly smaller than `raw` (and within [`MAX_DATA`]).
pub(super) fn compress_payload(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < COMPRESS_MIN_BYTES {
        return None;
    }
    let mut encoder = DeflateEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::fast());
    encoder.write_all(raw).ok()?;
    let compressed = encoder.finish().ok()?;
    if compressed.is_empty() || compressed.len() >= raw.len() || compressed.len() > MAX_DATA {
        return None;
    }
    Some(compressed)
}

/// Safely decompresses a [`Frame::DataCompressed`] payload, bounding output
/// strictly to `1..=MAX_DATA` bytes to prevent decompression bombs.
pub(super) fn decompress_payload(compressed: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = DeflateDecoder::new(compressed).take((MAX_DATA + 1) as u64);
    let mut out = Vec::with_capacity(compressed.len().saturating_mul(2).min(MAX_DATA));
    decoder
        .read_to_end(&mut out)
        .map_err(|_| Error::Malformed(DATA_COMPRESSED))?;
    if out.is_empty() {
        return Err(Error::Malformed(DATA_COMPRESSED));
    }
    if out.len() > MAX_DATA {
        return Err(Error::TooLarge(out.len()));
    }
    Ok(out)
}
