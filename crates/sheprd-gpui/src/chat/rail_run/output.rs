//! Passes a command's output on byte for byte, and reads its lines.

use std::io::{ErrorKind, Read, Write};

/// Bytes of one line that are read; the rest only pass through.
const MAX_LINE: usize = 8 * 1024;

/// Copies `from` to `to` as it comes, giving each line to `line`, until
/// either end closes. Then `from` closes too, so a command whose reader is
/// gone hears of it as it would without this between them.
pub(super) fn pass(mut from: impl Read, mut to: impl Write, mut line: impl FnMut(&str)) {
    let mut chunk = [0; 16 * 1024];
    let mut held = Vec::new();
    loop {
        let read = match from.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let Some(bytes) = chunk.get(..read) else {
            break;
        };
        if to.write_all(bytes).and_then(|()| to.flush()).is_err() {
            break;
        }
        for byte in bytes {
            // A carriage return ends a line a runner draws over.
            if matches!(byte, b'\n' | b'\r') {
                if !held.is_empty() {
                    line(&String::from_utf8_lossy(&held));
                    held.clear();
                }
            } else if held.len() < MAX_LINE {
                held.push(*byte);
            }
        }
    }
    if !held.is_empty() {
        line(&String::from_utf8_lossy(&held));
    }
}
