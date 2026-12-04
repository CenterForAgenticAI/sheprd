//! How the live socket writes a message: one JSON text frame, or, for a
//! phone that connected with `?compress=deflate`, a `home` or
//! `home_changes` as one binary frame of raw DEFLATE (RFC 1951). The binary
//! frames of one socket continue a single stream, each ending in a sync
//! flush, so a phone inflates every frame in full as it arrives. JSON
//! compresses about sixfold, and a message that repeats much of one within
//! the stream's last 32 KiB, such as a workspace sent again after one row
//! changed, costs little more than what differs.
//!
//! Only the lists are compressed. Compressing a secret alongside text an
//! attacker chooses lets whoever sees frame sizes guess the secret
//! (CRIME, BREACH), and a terminal screen or a transcript can hold both: a
//! token printed on screen beside a page an agent read. Those go out as
//! text.

use super::wire::ServerMessage;
use axum::extract::ws::Message;
use flate2::{Compress, CompressError, Compression, FlushCompress};
use serde::Deserialize;

/// What a phone asks of its live socket, in the upgrade's query.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct LiveQuery {
    /// `deflate` to take messages compressed; anything else, or nothing,
    /// takes them as text.
    #[serde(default)]
    compress: Option<String>,
}

impl LiveQuery {
    /// The encoding the socket writes with.
    pub(crate) fn encoding(&self) -> Encoding {
        match self.compress.as_deref() {
            Some("deflate") => {
                Encoding::Deflate(Box::new(Compress::new(Compression::default(), false)))
            }
            _ => Encoding::Text,
        }
    }
}

/// How one socket's messages go out.
pub(crate) enum Encoding {
    Text,
    /// The socket's one compression stream.
    Deflate(Box<Compress>),
}

impl Encoding {
    /// `json`, the text of `message`, as the frame to send.
    pub(crate) fn frame(
        &mut self,
        message: &ServerMessage,
        json: String,
    ) -> Result<Message, CompressError> {
        match self {
            Self::Deflate(stream) if compresses(message) => {
                Ok(Message::Binary(deflate(stream, json.as_bytes())?.into()))
            }
            Self::Deflate(_) | Self::Text => Ok(Message::Text(json.into())),
        }
    }
}

/// Whether `message` goes out compressed: only the lists, which carry no
/// terminal screen or transcript.
fn compresses(message: &ServerMessage) -> bool {
    matches!(
        message,
        ServerMessage::Home { .. } | ServerMessage::HomeChanges { .. }
    )
}

/// `input` through `stream`, flushed so the bytes returned inflate to all
/// of it: they end at a byte boundary with an empty stored block.
fn deflate(stream: &mut Compress, input: &[u8]) -> Result<Vec<u8>, CompressError> {
    let mut out = Vec::with_capacity(input.len() / 4 + 64);
    let mut read = 0;
    loop {
        if out.len() == out.capacity() {
            out.reserve(out.capacity());
        }
        let before = stream.total_in();
        stream.compress_vec(&input[read..], &mut out, FlushCompress::Sync)?;
        read += usize::try_from(stream.total_in() - before).unwrap_or(usize::MAX);
        // Room left over means the flush finished.
        if read >= input.len() && out.len() < out.capacity() {
            return Ok(out);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests;
