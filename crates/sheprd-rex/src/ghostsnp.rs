//! Pure-Rust header and framing inspector for Ghostty's `GHOSTSNP` binary
//! terminal snapshot format (`src/terminal/snapshot/`).
//!
//! `sheprd-terminal` emulates raw VT streams with `alacritty_terminal` rather
//! than `libghostty`, so `RexTerminal` uses this module to validate incoming
//! `GHOSTSNP` payloads safely (checking magic, version, and length bounds
//! without panicking on truncated or hostile input) before hydrating the screen
//! via `block.capture` and continuing with live VT bytes.

use crate::wire::{GHOSTTY_SNAPSHOT_MAGIC, MAX_SNAPSHOT_BYTES};

/// Minimum valid `GHOSTSNP` header length: 8-byte magic + 2-byte version + 2-byte flags.
const MIN_HEADER_BYTES: usize = 12;

/// Parsed metadata from a `GHOSTSNP` binary snapshot header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub version: u16,
    pub flags: u16,
    pub total_bytes: usize,
}

/// Errors encountered while inspecting a `GHOSTSNP` snapshot blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    #[error("snapshot is empty or truncated")]
    Truncated,
    #[error("snapshot exceeds maximum allowed size")]
    TooLarge,
    #[error("snapshot missing GHOSTSNP magic header")]
    BadMagic,
    #[error("unsupported GHOSTSNP version {0}")]
    UnsupportedVersion(u16),
}

/// Validates and parses the leading header of a `GHOSTSNP` binary snapshot.
pub fn parse_header(bytes: &[u8]) -> Result<SnapshotHeader, SnapshotError> {
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(SnapshotError::TooLarge);
    }
    if bytes.len() < MIN_HEADER_BYTES {
        return Err(SnapshotError::Truncated);
    }
    if &bytes[..8] != GHOSTTY_SNAPSHOT_MAGIC {
        return Err(SnapshotError::BadMagic);
    }
    let version = u16::from_le_bytes([bytes[8], bytes[9]]);
    let flags = u16::from_le_bytes([bytes[10], bytes[11]]);
    if version == 0 {
        return Err(SnapshotError::UnsupportedVersion(version));
    }
    Ok(SnapshotHeader {
        version,
        flags,
        total_bytes: bytes.len(),
    })
}
