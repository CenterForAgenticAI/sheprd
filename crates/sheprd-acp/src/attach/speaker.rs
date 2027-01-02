//! Whether a connection is the chat's own agent's. The agent has the chat's
//! address, for its tools and hooks, and could say there that it is the
//! person.

use sheprd_client::{
    herdr::processes::{descends_from, local_identity},
    private_endpoint::Connection,
};

use crate::session::Speaker;

/// Who connected to `chat`, by the kernel's word. Everything this program
/// started is the agent's side: no client of the person's is.
pub(super) fn of(connection: &Connection, chat: &str) -> Speaker {
    connection.peer_process().map_or(Speaker::Client, |pid| {
        of_process(pid, std::process::id(), chat)
    })
}

fn of_process(pid: u32, program: u32, chat: &str) -> Speaker {
    // Where processes cannot be read, nobody's can.
    if pid == program || local_identity(program).is_none() {
        return Speaker::Client;
    }
    match descends_from(pid, program) {
        Some(false) if !knows(pid, chat) => Speaker::Client,
        // One already gone did not wait for an answer, as a client does.
        Some(_) | None => Speaker::Agent,
    }
}

/// Whether `pid` was started with the address of `chat` in its environment,
/// as a tool of the agent's that detached itself is.
#[cfg(target_os = "linux")]
fn knows(pid: u32, chat: &str) -> bool {
    use std::io::Read as _;
    /// Of an environment, read at most.
    const MAX: u64 = 4 * 1024 * 1024;
    let mut environ = Vec::new();
    let read = std::fs::File::open(format!("/proc/{pid}/environ"))
        .and_then(|file| file.take(MAX).read_to_end(&mut environ));
    let wanted = format!("{}={chat}", sheprd_chat_protocol::AGENT_CHAT_ENV);
    read.is_ok()
        && environ
            .split(|byte| *byte == 0)
            .any(|variable| variable == wanted.as_bytes())
}

#[cfg(not(target_os = "linux"))]
fn knows(_: u32, _: &str) -> bool {
    false
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;
