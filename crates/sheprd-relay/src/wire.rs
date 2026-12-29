//! The relay's QUIC protocol (ALPN `sheprd-relay/1`): a few fixed-size
//! binary headers, then raw bytes. No codegen and no length-prefixed
//! frames inside a session: a session is one QUIC stream, which already
//! carries ordered, flow-controlled bytes.
//!
//! Every stream a peer opens starts with one request:
//!
//! | Request | Bytes |
//! | --- | --- |
//! | Listen | `0x01`, key (33), signature (64), token length (1), token (0–255) |
//! | Dial | `0x02`, route (32), dial key (33), signature (64) |
//!
//! Keys are SEC1 compressed P-256, signatures `r ‖ s`. The relay answers
//! with one [`Status`] byte. After `Ok` on a dial, the stream is the
//! session.
//!
//! **Who may dial.** A listener names the keys allowed to dial it, on its
//! listen stream, which stays open for as long as it listens:
//!
//! | Message | Bytes |
//! | --- | --- |
//! | Dial keys | `0x20`, count (1, at most [`MAX_DIAL_KEYS`]), keys (33 each) |
//! | Pairing key | `0x21`, key (33), lifetime in seconds (2, big-endian, at most [`MAX_PAIRING_SECS`]) |
//! | Invitation | `0x22`, id (16), lifetime in seconds (2, big-endian, at most [`MAX_INVITATION_SECS`]), length (2, big-endian, 1 to [`MAX_INVITATION`]), sealed bytes |
//! | Card | `0x23`, id (16), lifetime in seconds (2, big-endian, at most [`MAX_INVITATION_SECS`]), length (4, big-endian, 1 to [`MAX_CARD`]), PNG bytes |
//! | Web shares | `0x24`, on (1: `0` or `1`) |
//! | ACME challenge | `0x25`, length (1: `0` to clear, or 43), value |
//! | Refusal notices | `0x26`, on (1: `0` or `1`) |
//!
//! Dial keys replace the whole set; sessions of a key no longer in it end
//! at once. A pairing key works for one dial before it expires. An
//! invitation is a shared session's link, sealed so the relay cannot read
//! it; anyone may fetch it by its id from `GET /v1/invitation/{id}` while
//! the listener listens and it has not expired. A card is a shared
//! session's link-preview image, public by design: `GET /share/{id}` names
//! it to link previewers and `GET /v1/card/{id}` serves it, on the same
//! terms. The relay answers each message with a status byte. Closing the
//! stream stops listening.
//!
//! A dial signed by a key the listener did not name answers
//! [`Status::Offline`], exactly as if no one listened, so a stranger who
//! learns a route cannot tell whether its computer is online, and its dial
//! never reaches the computer.
//!
//! **Refusal notices.** A listener that turned them on, on a relay whose
//! `/v1/info` says `refusal_notices`, hears of those refused dials: the
//! relay opens a stream that holds only [`REFUSED`], the refused key (33),
//! and how many times this hour it was refused (4, big-endian), at the
//! first refusal and at each doubling, for at most [`MAX_REFUSED_KEYS`]
//! keys an hour. Only the route's own listener is told, and the relay
//! logs none of it, so a stranger still learns nothing from the route,
//! while the computer learns which device keeps trying with a key it
//! dropped.
//!
//! For each accepted dial, the relay opens a stream to the listener that
//! starts with [`INCOMING`] and the dialer's key (33), so the computer
//! knows which device it is before the end-to-end handshake; after that,
//! it is the session.
//!
//! **Web shares** ([`crate::web_share`]): a listener that turned them on
//! also gets a stream for each browser that reaches `SHARE.HOST.ZONE`,
//! starting with [`crate::web_share::INCOMING_WEB`] and the visitor's
//! address; after that, it is the visitor's TLS. The ACME challenge
//! message sets the DNS-01 value the relay serves for the listener's host.
//!
//! Proofs sign a context and 32 bytes exported from the signer's own TLS
//! session (RFC 5705, label [`EXPORTER_LABEL`]). The export differs on
//! every connection, so a proof cannot be replayed or passed through
//! another relay, and it costs no round trip.

use crate::{
    RouteId,
    web_share::{ACME_VALUE_LEN, AcmeValue},
};
use sha2::{Digest, Sha256};

/// The ALPN protocol id peers and relay agree on.
pub const ALPN: &[u8] = b"sheprd-relay/1";
/// The TLS exporter label for listen and dial proofs.
pub const EXPORTER_LABEL: &[u8] = b"EXPORTER-sheprd-relay-listen";
/// How many exported bytes a proof covers.
pub const EXPORTER_LEN: usize = 32;
/// What a listener signs ahead of the exported bytes.
pub const LISTEN_CONTEXT: &[u8] = b"sheprd-relay/listen/quic/v1\0";
/// What a dialer signs ahead of the exported bytes and the route.
pub const DIAL_CONTEXT: &[u8] = b"sheprd-relay/dial/quic/v1\0";
/// The first byte of a stream the relay opens to a listener.
pub const INCOMING: u8 = 0x10;
/// The first byte of a stream that tells a listener of refused dials.
pub const REFUSED: u8 = 0x12;
/// The bytes after [`REFUSED`]: the key, then the count.
pub const REFUSED_LEN: usize = KEY_LEN + 4;
/// The most refused keys a listener hears of in one hour.
pub const MAX_REFUSED_KEYS: usize = 32;
/// The most dial keys one listener may name: its paired devices.
pub const MAX_DIAL_KEYS: usize = 64;
/// The longest a pairing key may live.
pub const MAX_PAIRING_SECS: u16 = 600;
/// Bidirectional streams one QUIC connection may have open at once: a
/// phone's sessions to a few computers, or a computer's listen stream and
/// its sessions.
pub const MAX_STREAMS: u32 = 64;
/// The longest an invitation may be held: a shared session's longest life.
pub const MAX_INVITATION_SECS: u16 = 12 * 60 * 60;
/// The most sealed bytes one invitation may hold.
pub const MAX_INVITATION: usize = 4096;
/// The most bytes one link-preview card may hold.
pub const MAX_CARD: usize = 384 * 1024;
/// The most bytes one sealed static session snapshot may hold (1 MiB).
pub const MAX_STATIC_SHARE: usize = 1024 * 1024;
/// The longest lifetime a static session snapshot may ask for on the wire:
/// 7 days. Each relay enforces its own configured maximum on top of this.
pub const MAX_STATIC_SHARE_SECS: u32 = 7 * 24 * 60 * 60;
/// A static snapshot's owner delete token length.
pub const DELETE_TOKEN_LEN: usize = 32;
/// A random secret allowing the publisher to delete a static snapshot early.
pub type DeleteToken = [u8; DELETE_TOKEN_LEN];
/// Domain separator for hashing a static snapshot's delete token.
pub const STATIC_DELETE_DOMAIN: &[u8] = b"sheprd-relay/static-delete/v1\0";
/// An invitation's public id.
pub type InvitationId = [u8; INVITATION_ID_LEN];
pub const INVITATION_ID_LEN: usize = 16;

/// A SEC1 compressed P-256 public key.
pub type Key = [u8; KEY_LEN];
/// An ECDSA P-256 signature, `r ‖ s`.
pub type Signature = [u8; SIGNATURE_LEN];

const LISTEN: u8 = 0x01;
const DIAL: u8 = 0x02;
const PUBLISH_STATIC: u8 = 0x03;
const DELETE_STATIC: u8 = 0x04;
const DIAL_KEYS: u8 = 0x20;
const PAIRING_KEY: u8 = 0x21;
const INVITATION: u8 = 0x22;
const INVITATION_HEADER: usize = 1 + INVITATION_ID_LEN + 2 + 2;
const CARD: u8 = 0x23;
const CARD_HEADER: usize = 1 + INVITATION_ID_LEN + 2 + 4;
const WEB: u8 = 0x24;
const ACME_TXT: u8 = 0x25;
const REFUSALS: u8 = 0x26;
const _: () = assert!(ACME_VALUE_LEN <= u8::MAX as usize);
const PUBLISH_STATIC_HEADER: usize =
    1 + INVITATION_ID_LEN + 4 + DELETE_TOKEN_LEN + 4 + INVITATION_ID_LEN + 4 + 1;
const DELETE_STATIC_HEADER: usize = 1 + INVITATION_ID_LEN + DELETE_TOKEN_LEN + 1;
pub const KEY_LEN: usize = 33;
pub const SIGNATURE_LEN: usize = 64;
const DIAL_LEN: usize = 1 + 32 + KEY_LEN + SIGNATURE_LEN;
/// The longest request: a listen with a 255-byte token.
pub const MAX_REQUEST: usize = 1 + KEY_LEN + SIGNATURE_LEN + 1 + 255;
const _: () = assert!(MAX_REQUEST >= PUBLISH_STATIC_HEADER + 255);
const _: () = assert!(MAX_REQUEST >= DELETE_STATIC_HEADER + 255);
/// The longest listener message: a card of the longest length.
pub const MAX_MESSAGE: usize = CARD_HEADER + MAX_CARD;
/// The longest listener message other than a card. Past it, a relay holds
/// a message only within a budget it shares among all listeners.
pub const MAX_SMALL_MESSAGE: usize = INVITATION_HEADER + MAX_INVITATION;
const _: () = assert!(MAX_SMALL_MESSAGE >= 2 + KEY_LEN * MAX_DIAL_KEYS);

/// What a peer asks for on a new stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    /// Listen on the route of `key`, proved by `signature`.
    Listen {
        key: Key,
        signature: Signature,
        token: Vec<u8>,
    },
    /// Reach the listener on `route`, as the holder of `key`.
    Dial {
        key: Key,
        route: RouteId,
        signature: Signature,
    },
    /// Publish an encrypted static session snapshot (and optional PNG card)
    /// that stays on the relay for `seconds` even after the publisher disconnects.
    /// After the relay answers `Status::Ok` to this header, the client writes
    /// `payload_len` sealed bytes followed by `card_len` PNG bytes.
    PublishStatic {
        id: InvitationId,
        seconds: u32,
        delete_hash: [u8; DELETE_TOKEN_LEN],
        payload_len: u32,
        card_id: InvitationId,
        card_len: u32,
        token: Vec<u8>,
    },
    /// Delete a previously published static snapshot (and its card) early by
    /// proving its `delete_token`.
    DeleteStatic {
        id: InvitationId,
        delete_token: DeleteToken,
        token: Vec<u8>,
    },
}

/// What a listener sends on its listen stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Message {
    /// The keys allowed to dial, replacing the previous set.
    DialKeys(Vec<Key>),
    /// A key allowed one dial within `seconds`, for pairing a new device.
    PairingKey { key: Key, seconds: u16 },
    /// Sealed bytes anyone may fetch by `id` for `seconds`, while this
    /// listener listens.
    Invitation {
        id: InvitationId,
        seconds: u16,
        sealed: Vec<u8>,
    },
    /// A link-preview PNG anyone may fetch by `id` for `seconds`, while
    /// this listener listens.
    Card {
        id: InvitationId,
        seconds: u16,
        png: Vec<u8>,
    },
    /// Whether browsers may reach this listener's web shares.
    Web(bool),
    /// The DNS-01 value the relay serves for this listener's host, or
    /// `None` to stop serving one.
    AcmeTxt(Option<AcmeValue>),
    /// Whether to hear of dials refused for a key not named.
    Refusals(bool),
}

/// Dials the relay refused for `key`, a key the listener did not name:
/// `count` this hour, as of this notice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Refused {
    pub key: Key,
    pub count: u32,
}

impl Refused {
    /// The stream's whole header, [`REFUSED`] first.
    #[must_use]
    pub fn encode(&self) -> [u8; 1 + REFUSED_LEN] {
        let mut bytes = [0; 1 + REFUSED_LEN];
        bytes[0] = REFUSED;
        bytes[1..=KEY_LEN].copy_from_slice(&self.key);
        bytes[1 + KEY_LEN..].copy_from_slice(&self.count.to_be_bytes());
        bytes
    }

    /// Reads the bytes after [`REFUSED`].
    #[must_use]
    pub fn decode(bytes: &[u8; REFUSED_LEN]) -> Self {
        Self {
            key: array(&bytes[..KEY_LEN]),
            count: u32::from_be_bytes(array(&bytes[KEY_LEN..])),
        }
    }
}

/// A short, stable name for a dial key in a computer's own logs: the
/// first eight base64url characters of its SHA-256. Enough to tell keys
/// apart and match one a device shows, too few to stand in for it.
#[must_use]
pub fn key_fingerprint(key: &Key) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut text = URL_SAFE_NO_PAD.encode(Sha256::digest(key));
    text.truncate(8);
    text
}

/// Why bytes are not a request or message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Malformed {
    /// The first byte names nothing.
    Kind(u8),
    /// More dial keys than [`MAX_DIAL_KEYS`].
    Keys,
    /// A pairing key's or invitation's lifetime is zero or over its most.
    Lifetime,
    /// An invitation is empty or longer than [`MAX_INVITATION`].
    Invitation,
    /// A card is empty or longer than [`MAX_CARD`].
    Card,
    /// A static snapshot is empty or longer than [`MAX_STATIC_SHARE`].
    StaticShare,
    /// A token longer than 255 bytes cannot be encoded.
    Token,
    /// A web share or refusal notice flag other than 0 or 1, or an ACME
    /// value that is not 43 base64url characters.
    Web,
}

/// How far a buffer gets toward a whole request or message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Parse<T> {
    /// The whole thing, and how many bytes it took.
    Done(T, usize),
    /// At least this many bytes in total are needed.
    Need(usize),
}

fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut fixed = [0; N];
    fixed.copy_from_slice(bytes);
    fixed
}

impl Request {
    /// Encodes the request as it goes on the wire.
    pub fn encode(&self) -> Result<Vec<u8>, Malformed> {
        match self {
            Self::Listen {
                key,
                signature,
                token,
            } => {
                let length = u8::try_from(token.len()).map_err(|_| Malformed::Token)?;
                let mut bytes = Vec::with_capacity(1 + KEY_LEN + SIGNATURE_LEN + 1 + token.len());
                bytes.push(LISTEN);
                bytes.extend_from_slice(key);
                bytes.extend_from_slice(signature);
                bytes.push(length);
                bytes.extend_from_slice(token);
                Ok(bytes)
            }
            Self::Dial {
                key,
                route,
                signature,
            } => {
                let mut bytes = Vec::with_capacity(DIAL_LEN);
                bytes.push(DIAL);
                bytes.extend_from_slice(route.as_bytes());
                bytes.extend_from_slice(key);
                bytes.extend_from_slice(signature);
                Ok(bytes)
            }
            Self::PublishStatic {
                id,
                seconds,
                delete_hash,
                payload_len,
                card_id,
                card_len,
                token,
            } => {
                if *seconds == 0 || *seconds > MAX_STATIC_SHARE_SECS {
                    return Err(Malformed::Lifetime);
                }
                let payload = usize::try_from(*payload_len).map_err(|_| Malformed::StaticShare)?;
                if payload == 0 || payload > MAX_STATIC_SHARE {
                    return Err(Malformed::StaticShare);
                }
                let card = usize::try_from(*card_len).map_err(|_| Malformed::Card)?;
                if card > MAX_CARD || (card == 0 && *card_id != [0; INVITATION_ID_LEN]) {
                    return Err(Malformed::Card);
                }
                let token_len = u8::try_from(token.len()).map_err(|_| Malformed::Token)?;
                let mut bytes = Vec::with_capacity(PUBLISH_STATIC_HEADER + token.len());
                bytes.push(PUBLISH_STATIC);
                bytes.extend_from_slice(id);
                bytes.extend_from_slice(&seconds.to_be_bytes());
                bytes.extend_from_slice(delete_hash);
                bytes.extend_from_slice(&payload_len.to_be_bytes());
                bytes.extend_from_slice(card_id);
                bytes.extend_from_slice(&card_len.to_be_bytes());
                bytes.push(token_len);
                bytes.extend_from_slice(token);
                Ok(bytes)
            }
            Self::DeleteStatic {
                id,
                delete_token,
                token,
            } => {
                let token_len = u8::try_from(token.len()).map_err(|_| Malformed::Token)?;
                let mut bytes = Vec::with_capacity(DELETE_STATIC_HEADER + token.len());
                bytes.push(DELETE_STATIC);
                bytes.extend_from_slice(id);
                bytes.extend_from_slice(delete_token);
                bytes.push(token_len);
                bytes.extend_from_slice(token);
                Ok(bytes)
            }
        }
    }

    /// Reads a request from the start of `bytes`, or says how many bytes
    /// it needs. Never asks for more than [`MAX_REQUEST`].
    pub fn parse(bytes: &[u8]) -> Result<Parse<Self>, Malformed> {
        let Some(&kind) = bytes.first() else {
            return Ok(Parse::Need(1));
        };
        match kind {
            DIAL => {
                let Some(fields) = bytes.get(1..DIAL_LEN) else {
                    return Ok(Parse::Need(DIAL_LEN));
                };
                let (route, rest) = fields.split_at(32);
                let (key, signature) = rest.split_at(KEY_LEN);
                Ok(Parse::Done(
                    Self::Dial {
                        key: array(key),
                        route: RouteId::from_bytes(array(route)),
                        signature: array(signature),
                    },
                    DIAL_LEN,
                ))
            }
            LISTEN => {
                let header = 1 + KEY_LEN + SIGNATURE_LEN + 1;
                let Some(&length) = bytes.get(header - 1) else {
                    return Ok(Parse::Need(header));
                };
                let total = header + usize::from(length);
                let Some(token) = bytes.get(header..total) else {
                    return Ok(Parse::Need(total));
                };
                Ok(Parse::Done(
                    Self::Listen {
                        key: array(&bytes[1..=KEY_LEN]),
                        signature: array(&bytes[1 + KEY_LEN..header - 1]),
                        token: token.to_vec(),
                    },
                    total,
                ))
            }
            PUBLISH_STATIC => {
                let Some(header) = bytes.get(..PUBLISH_STATIC_HEADER) else {
                    return Ok(Parse::Need(PUBLISH_STATIC_HEADER));
                };
                let id = array(&header[1..1 + INVITATION_ID_LEN]);
                let mut at = 1 + INVITATION_ID_LEN;
                let seconds = u32::from_be_bytes(array(&header[at..at + 4]));
                at += 4;
                if seconds == 0 || seconds > MAX_STATIC_SHARE_SECS {
                    return Err(Malformed::Lifetime);
                }
                let delete_hash = array(&header[at..at + DELETE_TOKEN_LEN]);
                at += DELETE_TOKEN_LEN;
                let payload_len = u32::from_be_bytes(array(&header[at..at + 4]));
                at += 4;
                let payload = usize::try_from(payload_len).map_err(|_| Malformed::StaticShare)?;
                if payload == 0 || payload > MAX_STATIC_SHARE {
                    return Err(Malformed::StaticShare);
                }
                let card_id = array(&header[at..at + INVITATION_ID_LEN]);
                at += INVITATION_ID_LEN;
                let card_len = u32::from_be_bytes(array(&header[at..at + 4]));
                at += 4;
                let card = usize::try_from(card_len).map_err(|_| Malformed::Card)?;
                if card > MAX_CARD || (card == 0 && card_id != [0; INVITATION_ID_LEN]) {
                    return Err(Malformed::Card);
                }
                let token_len = usize::from(header[at]);
                let total = PUBLISH_STATIC_HEADER + token_len;
                let Some(token) = bytes.get(PUBLISH_STATIC_HEADER..total) else {
                    return Ok(Parse::Need(total));
                };
                Ok(Parse::Done(
                    Self::PublishStatic {
                        id,
                        seconds,
                        delete_hash,
                        payload_len,
                        card_id,
                        card_len,
                        token: token.to_vec(),
                    },
                    total,
                ))
            }
            DELETE_STATIC => {
                let Some(header) = bytes.get(..DELETE_STATIC_HEADER) else {
                    return Ok(Parse::Need(DELETE_STATIC_HEADER));
                };
                let id = array(&header[1..1 + INVITATION_ID_LEN]);
                let at = 1 + INVITATION_ID_LEN;
                let delete_token = array(&header[at..at + DELETE_TOKEN_LEN]);
                let token_len = usize::from(header[at + DELETE_TOKEN_LEN]);
                let total = DELETE_STATIC_HEADER + token_len;
                let Some(token) = bytes.get(DELETE_STATIC_HEADER..total) else {
                    return Ok(Parse::Need(total));
                };
                Ok(Parse::Done(
                    Self::DeleteStatic {
                        id,
                        delete_token,
                        token: token.to_vec(),
                    },
                    total,
                ))
            }
            other => Err(Malformed::Kind(other)),
        }
    }
}

impl Message {
    /// Encodes the message as it goes on the wire.
    pub fn encode(&self) -> Result<Vec<u8>, Malformed> {
        match self {
            Self::DialKeys(keys) => {
                if keys.len() > MAX_DIAL_KEYS {
                    return Err(Malformed::Keys);
                }
                let mut bytes = Vec::with_capacity(2 + KEY_LEN * keys.len());
                bytes.push(DIAL_KEYS);
                bytes.push(u8::try_from(keys.len()).map_err(|_| Malformed::Keys)?);
                keys.iter().for_each(|key| bytes.extend_from_slice(key));
                Ok(bytes)
            }
            Self::PairingKey { key, seconds } => {
                if *seconds == 0 || *seconds > MAX_PAIRING_SECS {
                    return Err(Malformed::Lifetime);
                }
                let mut bytes = Vec::with_capacity(1 + KEY_LEN + 2);
                bytes.push(PAIRING_KEY);
                bytes.extend_from_slice(key);
                bytes.extend_from_slice(&seconds.to_be_bytes());
                Ok(bytes)
            }
            Self::Invitation {
                id,
                seconds,
                sealed,
            } => {
                if *seconds == 0 || *seconds > MAX_INVITATION_SECS {
                    return Err(Malformed::Lifetime);
                }
                if sealed.is_empty() || sealed.len() > MAX_INVITATION {
                    return Err(Malformed::Invitation);
                }
                let length = u16::try_from(sealed.len()).map_err(|_| Malformed::Invitation)?;
                let mut bytes = Vec::with_capacity(INVITATION_HEADER + sealed.len());
                bytes.push(INVITATION);
                bytes.extend_from_slice(id);
                bytes.extend_from_slice(&seconds.to_be_bytes());
                bytes.extend_from_slice(&length.to_be_bytes());
                bytes.extend_from_slice(sealed);
                Ok(bytes)
            }
            Self::Card { id, seconds, png } => {
                if *seconds == 0 || *seconds > MAX_INVITATION_SECS {
                    return Err(Malformed::Lifetime);
                }
                if png.is_empty() || png.len() > MAX_CARD {
                    return Err(Malformed::Card);
                }
                let length = u32::try_from(png.len()).map_err(|_| Malformed::Card)?;
                let mut bytes = Vec::with_capacity(CARD_HEADER + png.len());
                bytes.push(CARD);
                bytes.extend_from_slice(id);
                bytes.extend_from_slice(&seconds.to_be_bytes());
                bytes.extend_from_slice(&length.to_be_bytes());
                bytes.extend_from_slice(png);
                Ok(bytes)
            }
            Self::Web(on) => Ok(vec![WEB, u8::from(*on)]),
            Self::Refusals(on) => Ok(vec![REFUSALS, u8::from(*on)]),
            Self::AcmeTxt(None) => Ok(vec![ACME_TXT, 0]),
            Self::AcmeTxt(Some(value)) => {
                // 43 fits a byte: `ACME_VALUE_LEN` is checked above.
                let mut bytes = vec![ACME_TXT, ACME_VALUE_LEN as u8];
                bytes.extend_from_slice(value.as_bytes());
                Ok(bytes)
            }
        }
    }

    /// Reads a message from the start of `bytes`, or says how many bytes
    /// it needs. Never asks for more than [`MAX_MESSAGE`].
    pub fn parse(bytes: &[u8]) -> Result<Parse<Self>, Malformed> {
        let Some(&kind) = bytes.first() else {
            return Ok(Parse::Need(1));
        };
        match kind {
            DIAL_KEYS => {
                let Some(&count) = bytes.get(1) else {
                    return Ok(Parse::Need(2));
                };
                let count = usize::from(count);
                if count > MAX_DIAL_KEYS {
                    return Err(Malformed::Keys);
                }
                let total = 2 + KEY_LEN * count;
                let Some(keys) = bytes.get(2..total) else {
                    return Ok(Parse::Need(total));
                };
                let keys = keys.as_chunks::<KEY_LEN>().0.to_vec();
                Ok(Parse::Done(Self::DialKeys(keys), total))
            }
            PAIRING_KEY => {
                let total = 1 + KEY_LEN + 2;
                let Some(fields) = bytes.get(1..total) else {
                    return Ok(Parse::Need(total));
                };
                let seconds = u16::from_be_bytes([fields[KEY_LEN], fields[KEY_LEN + 1]]);
                if seconds == 0 || seconds > MAX_PAIRING_SECS {
                    return Err(Malformed::Lifetime);
                }
                Ok(Parse::Done(
                    Self::PairingKey {
                        key: array(&fields[..KEY_LEN]),
                        seconds,
                    },
                    total,
                ))
            }
            INVITATION => {
                let Some(header) = bytes.get(..INVITATION_HEADER) else {
                    return Ok(Parse::Need(INVITATION_HEADER));
                };
                let at = 1 + INVITATION_ID_LEN;
                let seconds = u16::from_be_bytes([header[at], header[at + 1]]);
                if seconds == 0 || seconds > MAX_INVITATION_SECS {
                    return Err(Malformed::Lifetime);
                }
                let length = usize::from(u16::from_be_bytes([header[at + 2], header[at + 3]]));
                if length == 0 || length > MAX_INVITATION {
                    return Err(Malformed::Invitation);
                }
                let total = INVITATION_HEADER + length;
                let Some(sealed) = bytes.get(INVITATION_HEADER..total) else {
                    return Ok(Parse::Need(total));
                };
                Ok(Parse::Done(
                    Self::Invitation {
                        id: array(&header[1..at]),
                        seconds,
                        sealed: sealed.to_vec(),
                    },
                    total,
                ))
            }
            CARD => {
                let Some(header) = bytes.get(..CARD_HEADER) else {
                    return Ok(Parse::Need(CARD_HEADER));
                };
                let at = 1 + INVITATION_ID_LEN;
                let seconds = u16::from_be_bytes([header[at], header[at + 1]]);
                if seconds == 0 || seconds > MAX_INVITATION_SECS {
                    return Err(Malformed::Lifetime);
                }
                let length = u32::from_be_bytes(array(&header[at + 2..CARD_HEADER]));
                let length = usize::try_from(length).map_err(|_| Malformed::Card)?;
                if length == 0 || length > MAX_CARD {
                    return Err(Malformed::Card);
                }
                let total = CARD_HEADER + length;
                let Some(png) = bytes.get(CARD_HEADER..total) else {
                    return Ok(Parse::Need(total));
                };
                Ok(Parse::Done(
                    Self::Card {
                        id: array(&header[1..at]),
                        seconds,
                        png: png.to_vec(),
                    },
                    total,
                ))
            }
            WEB => match bytes.get(1) {
                None => Ok(Parse::Need(2)),
                Some(0) => Ok(Parse::Done(Self::Web(false), 2)),
                Some(1) => Ok(Parse::Done(Self::Web(true), 2)),
                Some(_) => Err(Malformed::Web),
            },
            REFUSALS => match bytes.get(1) {
                None => Ok(Parse::Need(2)),
                Some(0) => Ok(Parse::Done(Self::Refusals(false), 2)),
                Some(1) => Ok(Parse::Done(Self::Refusals(true), 2)),
                Some(_) => Err(Malformed::Web),
            },
            ACME_TXT => {
                let Some(&length) = bytes.get(1) else {
                    return Ok(Parse::Need(2));
                };
                match usize::from(length) {
                    0 => Ok(Parse::Done(Self::AcmeTxt(None), 2)),
                    ACME_VALUE_LEN => {
                        let total = 2 + ACME_VALUE_LEN;
                        let Some(value) = bytes.get(2..total) else {
                            return Ok(Parse::Need(total));
                        };
                        let value = std::str::from_utf8(value)
                            .ok()
                            .and_then(AcmeValue::parse)
                            .ok_or(Malformed::Web)?;
                        Ok(Parse::Done(Self::AcmeTxt(Some(value)), total))
                    }
                    _ => Err(Malformed::Web),
                }
            }
            other => Err(Malformed::Kind(other)),
        }
    }
}

/// The relay's one-byte answer to a request or message.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Status {
    // Wire values: never renumber.
    Ok = 0,
    /// No one listens on the route, or not for this dial key.
    Offline = 1,
    /// The route or the relay holds as many sessions as it may.
    Busy = 2,
    /// The listener did not accept in time.
    Timeout = 3,
    /// Too many requests from this address.
    Limited = 4,
    /// A proof did not hold.
    Refused = 5,
    /// The listen token was missing or wrong.
    Forbidden = 6,
    /// The relay, or this user, holds as many listeners as it may.
    Full = 7,
    /// The request could not be read.
    Malformed = 8,
    /// More pairing keys at once than allowed.
    TooMany = 9,
    /// The relay does not offer what was asked: web shares without a zone.
    Unsupported = 10,
}

impl Status {
    #[must_use]
    pub const fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0 => Self::Ok,
            1 => Self::Offline,
            2 => Self::Busy,
            3 => Self::Timeout,
            4 => Self::Limited,
            5 => Self::Refused,
            6 => Self::Forbidden,
            7 => Self::Full,
            8 => Self::Malformed,
            9 => Self::TooMany,
            10 => Self::Unsupported,
            _ => return None,
        })
    }
}

/// QUIC application error codes the relay closes connections and resets
/// streams with.
pub mod code {
    /// A normal end: the other side of the session finished.
    pub const DONE: u32 = 0;
    /// The other side of the session went away.
    pub const PEER_GONE: u32 = 1;
    /// Nothing crossed the session for the idle timeout.
    pub const IDLE: u32 = 2;
    /// The session reached its longest allowed length.
    pub const EXPIRED: u32 = 3;
    /// A peer broke the protocol.
    pub const PROTOCOL: u32 = 4;
    /// Another connection proved the same key and took over the route.
    pub const REPLACED: u32 = 5;
    /// The relay is shutting down.
    pub const SHUTDOWN: u32 = 6;
    /// The listener stopped allowing the dial key this session used.
    pub const REVOKED: u32 = 7;
    /// One side's address was banned for misbehaving.
    pub const BANNED: u32 = 8;
}

/// The bytes a listener signs on a connection whose TLS exporter gave
/// `exported`.
#[must_use]
pub fn listen_signed(exported: &[u8; EXPORTER_LEN]) -> Vec<u8> {
    [LISTEN_CONTEXT, exported].concat()
}

/// The bytes a dialer signs to reach `route`, on a connection whose TLS
/// exporter gave `exported`.
#[must_use]
pub fn dial_signed(exported: &[u8; EXPORTER_LEN], route: &RouteId) -> Vec<u8> {
    [DIAL_CONTEXT, exported, route.as_bytes()].concat()
}

/// Domain-separated SHA-256 digest of a static snapshot's delete token.
#[must_use]
pub fn static_delete_hash(token: &DeleteToken) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(STATIC_DELETE_DOMAIN);
    hasher.update(token);
    hasher.finalize().into()
}
