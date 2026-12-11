//! Reads the server name from the start of a TLS connection, and nothing
//! else: the relay routes a web visitor by the `server_name` extension of
//! its ClientHello (RFC 6066) and forwards every byte it read, untouched.
//!
//! The reader is bounded and never panics: a ClientHello may span several
//! records, but the relay gives up past [`MAX_HELLO`] bytes, and bytes that
//! are not a TLS handshake answer [`Hello::NotTls`] at once.

use super::MAX_NAME;

/// The most bytes the relay reads looking for a ClientHello. A browser's,
/// post-quantum key share included, is under 2 KiB.
pub const MAX_HELLO: usize = 16 * 1024;

const RECORD_HEADER: usize = 5;
const HANDSHAKE: u8 = 0x16;
const CLIENT_HELLO: u8 = 0x01;
const SERVER_NAME: u16 = 0x0000;
const HOST_NAME: u8 = 0x00;
/// The largest TLS plaintext record (RFC 8446, section 5.1).
const MAX_RECORD: usize = 1 << 14;

/// How far the bytes read so far get toward a server name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Hello {
    /// A ClientHello has started but is not whole: read more, unless
    /// [`MAX_HELLO`] bytes are already in.
    Need,
    /// The ClientHello names this server, lowercased.
    Name(String),
    /// A whole ClientHello without a host name.
    NoName,
    /// Not a TLS ClientHello, or a malformed one.
    NotTls,
}

/// Reads the server name from `bytes`, the first bytes a visitor sent.
#[must_use]
pub fn read(bytes: &[u8]) -> Hello {
    let mut handshake = Vec::new();
    let mut at = 0;
    loop {
        let Some(header) = bytes.get(at..at + RECORD_HEADER) else {
            return need(at, bytes);
        };
        if header[0] != HANDSHAKE || header[1] != 0x03 {
            return Hello::NotTls;
        }
        let length = usize::from(u16::from_be_bytes([header[3], header[4]]));
        if length == 0 || length > MAX_RECORD {
            return Hello::NotTls;
        }
        let start = at + RECORD_HEADER;
        let Some(payload) = bytes.get(start..start + length) else {
            return need(start + length, bytes);
        };
        handshake.extend_from_slice(payload);
        at = start + length;
        if let Some(&kind) = handshake.first()
            && kind != CLIENT_HELLO
        {
            return Hello::NotTls;
        }
        let Some(size) = handshake.get(1..4) else {
            continue;
        };
        let size = usize::from(size[0]) << 16 | usize::from(size[1]) << 8 | usize::from(size[2]);
        if size + 4 > MAX_HELLO {
            return Hello::NotTls;
        }
        if let Some(body) = handshake.get(4..4 + size) {
            return client_hello(body).unwrap_or(Hello::NotTls);
        }
    }
}

/// `Need` while `wanted` bytes still fit in [`MAX_HELLO`].
fn need(wanted: usize, bytes: &[u8]) -> Hello {
    if wanted > MAX_HELLO || bytes.len() >= MAX_HELLO {
        Hello::NotTls
    } else {
        Hello::Need
    }
}

/// A cursor over a ClientHello's fields.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes = self.take(2)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    /// A vector with a one- or two-byte length.
    fn vector(&mut self, wide: bool) -> Option<Fields<'a>> {
        let length = if wide {
            usize::from(self.u16()?)
        } else {
            usize::from(self.u8()?)
        };
        Some(Fields(self.take(length)?))
    }
}

/// The server name in a ClientHello's body, or `None` when it is
/// malformed.
fn client_hello(body: &[u8]) -> Option<Hello> {
    let mut fields = Fields(body);
    fields.take(2 + 32)?; // legacy_version, random
    fields.vector(false)?; // legacy_session_id
    fields.vector(true)?; // cipher_suites
    fields.vector(false)?; // legacy_compression_methods
    if fields.0.is_empty() {
        return Some(Hello::NoName);
    }
    let mut extensions = fields.vector(true)?;
    while !extensions.0.is_empty() {
        let kind = extensions.u16()?;
        let mut data = extensions.vector(true)?;
        if kind != SERVER_NAME {
            continue;
        }
        let mut names = data.vector(true)?;
        while !names.0.is_empty() {
            let kind = names.u8()?;
            let name = names.vector(true)?.0;
            if kind == HOST_NAME {
                return host_name(name).map(Hello::Name);
            }
        }
        return Some(Hello::NoName);
    }
    Some(Hello::NoName)
}

/// A host name as DNS spells it, lowercased; `None` for anything else.
fn host_name(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_suffix(b".").unwrap_or(bytes);
    let allowed = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_');
    if bytes.is_empty() || bytes.len() > MAX_NAME || !bytes.iter().all(allowed) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).to_ascii_lowercase())
}
