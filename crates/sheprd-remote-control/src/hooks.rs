//! Webhooks between the two daemons (`docs/webhooks-plan.md`): remote
//! control receives a delivery through its relay and hands it, over the
//! automation daemon's `hooks.sock`, to `sheprd-automate`, which answers
//! with the HTTP status the sender sees. Remote control only carries the
//! request; which hook a token names, and what it starts, is the automation
//! daemon's to decide.
//!
//! One delivery per connection. Remote control writes a frame with the
//! [`Delivery`] as JSON, then a frame with the body; the automation daemon
//! answers with one frame holding an [`Answer`] as JSON. A frame is a
//! big-endian `u32` length, then that many bytes.

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// The most a body may hold.
pub const MAX_BODY: usize = 1 << 20;
/// The most headers a delivery may carry.
pub const MAX_HEADERS: usize = 64;
/// The most their names and values may hold together.
pub const MAX_HEADER_BYTES: usize = 16 * 1024;
/// The most a [`Delivery`] or [`Answer`] frame may hold: the headers, the
/// query, and room for the rest.
const MAX_META: usize = 2 * MAX_HEADER_BYTES + 4 * 1024;
/// A hook's token: 256 random bits in unpadded base64url.
pub const TOKEN_LEN: usize = 43;
/// Where a delivery is sent: `POST /h/{token}`.
pub const PATH_PREFIX: &str = "/h/";

/// Whether `token` has a token's shape; whether one exists is the
/// automation daemon's to say.
pub fn valid_token(token: &str) -> bool {
    token.len() == TOKEN_LEN
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Characters of a hooks label: 50 random bits in base32.
const LABEL_LEN: usize = 10;

/// Whether `host` is a name a Sheprd computer takes webhooks at,
/// `HOOKS.HOST.ZONE` in lowercase.
pub fn valid_host(host: &str) -> bool {
    let mut parts = host.splitn(3, '.');
    let (Some(label), Some(computer), Some(zone)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    host.len() <= sheprd_relay::web_share::MAX_NAME
        && label.len() == LABEL_LEN
        && label
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'2'..=b'7'))
        && sheprd_relay::web_share::HostLabel::parse(computer)
            .is_some_and(|parsed| parsed.as_str() == computer)
        && sheprd_relay::web_share::Zone::parse(zone).is_some_and(|parsed| parsed.as_str() == zone)
}

/// The name a hook's URL is sent to, lowercase, when it has the shape of
/// one some Sheprd computer made: `https://HOOKS.HOST.ZONE/h/TOKEN` and
/// nothing after.
pub fn url_host(url: &str) -> Option<String> {
    let (host, token) = url.strip_prefix("https://")?.split_once(PATH_PREFIX)?;
    let host = host.to_ascii_lowercase();
    (valid_host(&host) && valid_token(token)).then_some(host)
}

/// One delivery, as remote control received it. Nothing in it is trusted.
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

/// The automation daemon's answer: the status the sender gets.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub status: u16,
}

impl Answer {
    /// The statuses the plan allows the automation daemon to give; any
    /// other is a fault, which remote control answers 502.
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

/// The bytes remote control writes for `delivery` and its `body`.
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

/// Reads a delivery and its body, as the automation daemon does.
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

/// Writes `answer`, as the automation daemon does.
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

/// Reads an answer frame's body, after its length, as remote control does.
pub fn decode_answer(bytes: &[u8]) -> io::Result<Answer> {
    if bytes.len() > MAX_ANSWER {
        return Err(invalid("answer over its limit"));
    }
    serde_json::from_slice(bytes).map_err(|_| invalid("answer is not JSON"))
}

#[cfg(test)]
mod tests;
