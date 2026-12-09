//! Counting the usage of a file indexed before usage was recorded: its
//! records up to the cursor are read once more, in bounded pieces, for what
//! their replies used. Their events are already kept and are dropped.

use super::{CHUNK, MAX_RECORD};
use crate::{parse::Parser, redact::Redactor, usage::Usage};
use sheprd_client::herdr::AgentKind;
use std::io::{self, Read, Seek, SeekFrom};

/// A fresh parser that has read `file` up to `upto`, which ends a line, and
/// the usage it found there.
pub(super) fn read(
    file: &mut (impl Read + Seek),
    upto: u64,
    agent: AgentKind,
    redactor: &Redactor,
) -> io::Result<(Parser, Vec<Usage>)> {
    let mut parser = Parser::new();
    let mut usage = Vec::new();
    let mut events = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    // `pending` holds the start of a line the last piece cut; `skipping`
    // drops the rest of a line already longer than a record may be.
    let mut pending: Vec<u8> = Vec::new();
    let mut skipping = false;
    let mut start = 0u64;
    let mut read = 0u64;
    let mut piece = Vec::new();
    while read < upto {
        piece.clear();
        file.by_ref()
            .take(CHUNK.min(upto - read))
            .read_to_end(&mut piece)?;
        if piece.is_empty() {
            break;
        }
        read += piece.len() as u64;
        let mut from = 0;
        while let Some(end) = piece[from..].iter().position(|byte| *byte == b'\n') {
            let line = &piece[from..from + end];
            let length = pending.len() + line.len();
            if !skipping && length <= MAX_RECORD && length > 0 {
                pending.extend_from_slice(line);
                if let Ok(text) = std::str::from_utf8(&pending) {
                    parser.read(agent, start, text, redactor, &mut events, &mut usage);
                    events.clear();
                }
            }
            start += length as u64 + 1;
            pending.clear();
            skipping = false;
            from += end + 1;
        }
        let rest = &piece[from..];
        if skipping || pending.len() + rest.len() > MAX_RECORD {
            skipping = true;
            start += rest.len() as u64;
            // The skipped bytes still count toward where the next line starts.
            start += pending.len() as u64;
            pending.clear();
        } else {
            pending.extend_from_slice(rest);
        }
    }
    Ok((parser, usage))
}
