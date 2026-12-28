//! Webhooks through the relay (`docs/webhooks-plan.md`), when its operator
//! turns them on (`--webhooks`): an outside service such as GitHub sends a
//! small HTTPS request to the relay's own name, and the relay hands it to
//! the computer it names. No web zone, DNS, or certificate per computer.
//!
//! - `POST /hooks/{route}/{secret}/h/{token}`: the relay derives a dial key
//!   from the secret ([`crate::route::hooks_dial_key`]) and dials `route`
//!   with it, as for an install link ([`crate::install`]), so a computer is
//!   reached only while it names that key. It writes one [`Delivery`] with
//!   its body, reads one [`Answer`], and gives the sender that status and
//!   nothing else: no body, header, or page comes from the computer.
//!
//! Unlike a session, a delivery crosses the relay readable: the relay ends
//! the sender's TLS. It keeps and logs none of it. A sender that signs, as
//! GitHub does with a secret only it and the computer hold, cannot be
//! forged by the relay.
//!
//! A frame is a big-endian `u32` length, then that many bytes: the delivery
//! as JSON, then its body; the answer is one frame of JSON. The same frames
//! cross the socket between a computer's two daemons.

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

#[cfg(feature = "websocket-server")]
pub(crate) mod serve;

/// The most a body may hold.
pub const MAX_BODY: usize = 1 << 20;
/// The most headers a delivery may carry.
pub const MAX_HEADERS: usize = 64;
/// The most their names and values may hold together.
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// The most a [`Delivery`] or [`Answer`] frame may hold: the headers, the
/// query, and room for the rest.
pub const MAX_META: usize = 2 * MAX_HEADER_BYTES + 4 * 1024;
/// A hook's token: 256 random bits in unpadded base64url.
pub const TOKEN_LEN: usize = 43;

/// Whether `token` has a token's shape; whether one exists is the
/// computer's to say.
pub fn valid_token(token: &str) -> bool {
    token.len() == TOKEN_LEN
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Whether `content_type` is one a webhook sends.
pub fn accepted_type(content_type: &str) -> bool {
    let media = content_type.split(';').next().unwrap_or_default().trim();
    media.eq_ignore_ascii_case("application/json")
        || media.eq_ignore_ascii_case("application/x-www-form-urlencoded")
}

/// One delivery, as it was received. Nothing in it is trusted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    /// The path's token, already of a token's shape.
    pub token: String,
    /// Headers in the order they came, names in lowercase.
    pub headers: Vec<(String, String)>,
    /// The query string, without its `?`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// The sender's address and port, as the relay saw it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    /// When it arrived, in seconds since the Unix epoch.
    pub received_at: u64,
}

/// The computer's answer: the status the sender gets.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub status: u16,
}

impl Answer {
    /// The statuses a computer may give; any other is a fault, which the
    /// sender hears as 502.
    pub const ALLOWED: [u16; 7] = [200, 202, 401, 404, 413, 429, 503];

    pub fn is_allowed(self) -> bool {
        Self::ALLOWED.contains(&self.status)
    }
}

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// A frame holding `bytes`.
fn frame(bytes: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let length = u32::try_from(bytes.len()).map_err(|_| invalid("frame too long"))?;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

/// Reads one frame of at most `limit` bytes.
fn read_frame(reader: &mut impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = usize::try_from(u32::from_be_bytes(length)).map_err(|_| invalid("frame"))?;
    if length > limit {
        return Err(invalid("frame over its limit"));
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// The bytes written for `delivery` and its `body`.
pub fn encode_delivery(delivery: &Delivery, body: &[u8]) -> io::Result<Vec<u8>> {
    if body.len() > MAX_BODY {
        return Err(invalid("body over its limit"));
    }
    let meta = serde_json::to_vec(delivery).map_err(io::Error::other)?;
    if meta.len() > MAX_META {
        return Err(invalid("delivery over its limit"));
    }
    let mut out = Vec::with_capacity(8 + meta.len() + body.len());
    frame(&meta, &mut out)?;
    frame(body, &mut out)?;
    Ok(out)
}

/// Reads a delivery and its body, as [`encode_delivery`] wrote them.
pub fn read_delivery(reader: &mut impl Read) -> io::Result<(Delivery, Vec<u8>)> {
    let meta = read_frame(reader, MAX_META)?;
    let delivery: Delivery =
        serde_json::from_slice(&meta).map_err(|_| invalid("delivery is not JSON"))?;
    if !valid_token(&delivery.token) || delivery.headers.len() > MAX_HEADERS {
        return Err(invalid("delivery out of bounds"));
    }
    let body = read_frame(reader, MAX_BODY)?;
    Ok((delivery, body))
}

/// Writes `answer` as one frame.
pub fn write_answer(writer: &mut impl Write, answer: Answer) -> io::Result<()> {
    let mut out = Vec::new();
    frame(
        &serde_json::to_vec(&answer).map_err(io::Error::other)?,
        &mut out,
    )?;
    writer.write_all(&out)?;
    writer.flush()
}

/// The most an answer frame's length may say.
pub const MAX_ANSWER: usize = 256;

/// Reads an answer frame's body, after its length.
pub fn decode_answer(bytes: &[u8]) -> io::Result<Answer> {
    if bytes.len() > MAX_ANSWER {
        return Err(invalid("answer over its limit"));
    }
    serde_json::from_slice(bytes).map_err(|_| invalid("answer is not JSON"))
}

#[cfg(test)]
mod tests;
