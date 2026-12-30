//! What the supervised hypervisor processes share.
#![allow(unsafe_code)]

use std::{
    io::Read,
    os::unix::process::CommandExt as _,
    process::Command,
    sync::{Mutex, PoisonError},
};

/// How much of a process's last output is kept for diagnostics.
const TAIL_BYTES: usize = 8192;

/// Has the kernel end the process once the thread that starts it is gone, so
/// a crash leaves none behind. Start it from a thread that outlives it.
pub(super) fn end_with_parent(command: &mut Command) {
    // SAFETY: `set_parent_process_death_signal` calls `prctl(PR_SET_PDEATHSIG, SIGTERM)`,
    // which is async-signal-safe, and nothing else runs between fork and exec.
    unsafe {
        command.pre_exec(|| {
            let _ = rustix::process::set_parent_process_death_signal(Some(
                rustix::process::Signal::TERM,
            ));
            Ok(())
        });
    }
}

/// Reads `output` until it closes, keeping its end in `tail`.
pub(super) fn keep_tail(mut output: impl Read, tail: &Mutex<String>) {
    let mut buffer = [0u8; 4096];
    while let Ok(read) = output.read(&mut buffer) {
        if read == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&buffer[..read]);
        let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
        tail.push_str(&text);
        if tail.len() > TAIL_BYTES {
            let cut = tail.ceil_char_boundary(tail.len() - TAIL_BYTES);
            tail.drain(..cut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_end_and_whole_characters() {
        let tail = Mutex::new(String::new());
        let text = format!("start{}end", "é".repeat(TAIL_BYTES));
        keep_tail(text.as_bytes(), &tail);
        let tail = tail.into_inner().unwrap_or_default();
        assert!(tail.len() <= TAIL_BYTES);
        assert!(tail.ends_with("end") && !tail.contains("start"));
    }
}
