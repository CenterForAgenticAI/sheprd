//! Runs the GitHub CLI for an answer: its own sign-in, no prompt, a deadline,
//! and bounded output, so a slow or huge answer never holds anything up.

use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The most kept of what `gh` says went wrong.
const MAX_ERROR: u64 = 4 * 1024;
/// The most characters of it an [`Error`] shows.
const MAX_REASON: usize = 200;
const POLL: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `gh`'s own words, the first line of them.
    #[error("{0}")]
    Failed(String),
    #[error("cannot run gh: {0}")]
    Start(#[source] std::io::Error),
    #[error("GitHub took too long to answer")]
    Timeout,
    #[error("gh: {0}")]
    Wait(#[source] std::io::Error),
}

/// What `command`, a `gh` command, prints, at most `limit` bytes of it.
/// Blocks for up to `timeout`.
pub fn run(command: &mut Command, timeout: Duration, limit: u64) -> Result<Vec<u8>, Error> {
    let mut child = command
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Error::Start)?;
    let stdout = child.stdout.take().map(|out| read(out, limit));
    let stderr = child.stderr.take().map(|err| read(err, MAX_ERROR));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Timeout);
            }
            Err(error) => return Err(Error::Wait(error)),
        }
    };
    let output = stdout.and_then(|out| out.join().ok()).unwrap_or_default();
    if status.success() {
        return Ok(output);
    }
    let error = stderr.and_then(|err| err.join().ok()).unwrap_or_default();
    let error = String::from_utf8_lossy(&error);
    let reason = error.lines().find(|line| !line.trim().is_empty());
    Err(Error::Failed(sheprd_chat_protocol::excerpt::one_line(
        reason.unwrap_or("gh failed"),
        MAX_REASON,
    )))
}

/// Reads at most `limit` bytes of `from` on a thread of its own, so a full
/// pipe never blocks `gh`.
fn read(from: impl Read + Send + 'static, limit: u64) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut from = from;
        let _ = from.by_ref().take(limit).read_to_end(&mut bytes);
        // Whatever is past the limit is drained, so `gh` can exit.
        let _ = std::io::copy(&mut from, &mut std::io::sink());
        bytes
    })
}
