//! `sheprd chat pr`: an agent in a Sheprd chat lists, or reads, the pull
//! requests that chat's rail shows. The chat program gives its agent its
//! own endpoint in [`sheprd_chat_protocol::AGENT_CHAT_ENV`], so the command reaches that chat
//! directly over its attach socket, as a command-line client, with or
//! without the app running. Nothing else is read or sent. The connection and
//! acknowledgement are shared with [`super::notes`].

mod error;

pub(crate) use error::{Error, Result};

use sheprd_chat_protocol::{
    ClientKind, ClientMessage, Command, CommandId, EndpointId, PullRequest, REVISION,
    ServerMessage, VERSION,
    disk_watch::{self, DiskListed},
    load_watch::{self, LoadListed, Metric},
    read_frame, watch, write_frame,
};
use sheprd_client::private_endpoint::Connection;
use std::{
    ffi::OsStr,
    io::{BufReader, BufWriter, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How long the chat has to answer, from connecting to its last message.
const WAIT: Duration = Duration::from_secs(5);
/// Messages read past while waiting for the answer: a working chat streams
/// its changes to every client, this one included.
const MAX_MESSAGES: usize = 4096;

/// Where the chat the caller is the agent of listens, from
/// [`sheprd_chat_protocol::AGENT_CHAT_ENV`] as `value` gives it.
pub(crate) fn address(value: Option<&OsStr>) -> Result<PathBuf> {
    sheprd_chat_protocol::endpoint_address(&endpoint(value)?).ok_or(Error::NoEndpointDir)
}

/// The chat `value`, as [`address`] takes it, names.
pub(super) fn endpoint(value: Option<&OsStr>) -> Result<EndpointId> {
    let value = value.ok_or(Error::NoChat)?;
    value
        .to_str()
        .and_then(|value| value.parse().ok())
        .ok_or(Error::InvalidEndpoint)
}

/// Reads the greeting's pane id (if any) and initial transcript snapshot.
pub(super) fn read_snapshot(
    reader: &mut impl Read,
) -> Result<(Option<String>, sheprd_chat_protocol::Transcript)> {
    let deadline = Instant::now() + WAIT;
    let mut pane = None;
    for _ in 0..MAX_MESSAGES {
        match next(reader, deadline)? {
            ServerMessage::Welcome {
                pane: welcome_pane, ..
            } => pane = welcome_pane,
            ServerMessage::Snapshot { transcript, .. } => return Ok((pane, *transcript)),
            ServerMessage::Bye { .. } => return Err(Error::Refused),
            _ => {}
        }
    }
    Err(Error::Timeout)
}

/// The pull requests the chat lists, oldest first.
pub(crate) fn list(chat: &Path) -> Result<Vec<PullRequest>> {
    let (mut reader, _writer) = connect(chat)?;
    let (_, transcript) = read_snapshot(&mut reader)?;
    Ok(transcript.pull_requests)
}

/// Adds the pull request at `url` to the chat's list; what it lists after.
pub(crate) fn add(chat: &Path, url: &str) -> Result<PullRequest> {
    let pull = PullRequest::parse(url.trim()).ok_or(Error::InvalidUrl)?;
    let (mut reader, mut writer) = connect(chat)?;
    let id = CommandId::random();
    let command = ClientMessage::Command {
        command: Command::AddPullRequest {
            url: pull.url.clone(),
        },
        id,
    };
    write_frame(&mut writer, &command)?;
    writer.flush()?;
    acked(&mut reader, id)?;
    Ok(pull)
}

/// What the chat watches for its agent ([`sheprd_chat_protocol::watch`]).
pub(crate) struct Watching {
    pub(crate) pulls: Vec<watch::Listed>,
    pub(crate) loads: Vec<LoadListed>,
    pub(crate) disk: Option<DiskListed>,
}

/// Everything the chat watches for its agent.
pub(crate) fn watches(chat: &Path) -> Result<Watching> {
    let (mut reader, _writer) = connect(chat)?;
    let (_, transcript) = read_snapshot(&mut reader)?;
    let panels = &transcript.rail_panels;
    Ok(Watching {
        pulls: watch::listed(panels),
        loads: load_watch::listed(panels),
        disk: disk_watch::listed(panels),
    })
}

/// Has the chat watch the pull request at `url`; the one it watches.
pub(crate) fn watch(chat: &Path, url: &str, each: bool) -> Result<PullRequest> {
    let pull = PullRequest::parse(url.trim()).ok_or(Error::InvalidUrl)?;
    let url = pull.url.clone();
    send(chat, Command::WatchPullRequest { url, each })?;
    Ok(pull)
}

/// Has the chat wake its agent once use of `metric` averages under `below`
/// percent over `seconds`.
pub(crate) fn watch_load(chat: &Path, metric: Metric, below: u8, seconds: u32) -> Result<()> {
    let command = match metric {
        Metric::Cpu => Command::WatchCpu { below, seconds },
        Metric::Memory => Command::WatchMemory { below, seconds },
    };
    send(chat, command)
}

/// Has the chat tell its agent when the worktree at `path`, which the agent
/// made, is deleted.
pub(crate) fn watch_worktree(
    chat: &Path,
    worktree: sheprd_chat_protocol::StartedWorktree,
) -> Result<()> {
    send(chat, Command::WatchWorktree { worktree })
}

/// Has the chat this command's agent runs in, if any, know that the agent
/// closed these itself. They are closed either way, and an older chat program
/// does not know the command.
pub(crate) fn agent_closed(closed: sheprd_chat_protocol::AgentClosed) {
    if closed != Default::default()
        && let Some(chat) = caller()
    {
        let _ = send(&chat, Command::AgentClosed { closed });
    }
}

/// The chat whose agent runs this command.
pub(crate) fn caller() -> Option<PathBuf> {
    address(std::env::var_os(sheprd_chat_protocol::AGENT_CHAT_ENV).as_deref()).ok()
}

/// Has the chat stop waiting for `metric`.
pub(crate) fn unwatch_load(chat: &Path, metric: Metric) -> Result<()> {
    let command = match metric {
        Metric::Cpu => Command::UnwatchCpu,
        Metric::Memory => Command::UnwatchMemory,
    };
    send(chat, command)
}

/// Has the chat wake its agent once `free_gb` gigabytes are free where it
/// works.
pub(crate) fn watch_disk(chat: &Path, free_gb: u32) -> Result<()> {
    send(chat, Command::WatchDisk { free_gb })
}

/// Has the chat stop waiting for disk space.
pub(crate) fn unwatch_disk(chat: &Path) -> Result<()> {
    send(chat, Command::UnwatchDisk)
}

/// Has the chat stop watching the pull request at `url`, or every one.
pub(crate) fn unwatch(chat: &Path, url: Option<&str>) -> Result<Option<PullRequest>> {
    let pull = match url {
        Some(url) => Some(PullRequest::parse(url.trim()).ok_or(Error::InvalidUrl)?),
        None => None,
    };
    let url = pull.as_ref().map(|pull| pull.url.clone());
    send(chat, Command::UnwatchPullRequest { url })?;
    Ok(pull)
}

/// Sends `command` and waits for the chat to take it.
pub(super) fn send(chat: &Path, command: Command) -> Result<()> {
    let (mut reader, mut writer) = connect(chat)?;
    let id = CommandId::random();
    write_frame(&mut writer, &ClientMessage::Command { command, id })?;
    writer.flush()?;
    acked(&mut reader, id)
}

/// Waits for the chat to acknowledge the command `id`: `Ok` once it took
/// it, or the rejection it gave.
pub(super) fn acked(reader: &mut impl Read, id: CommandId) -> Result<()> {
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match next(reader, deadline)? {
            ServerMessage::Ack {
                id: acked,
                rejected,
            } if acked == id => {
                return match rejected {
                    Some(rejection) => Err(Error::Rejected(rejection)),
                    None => Ok(()),
                };
            }
            ServerMessage::Bye { .. } => return Err(Error::Refused),
            _ => {}
        }
    }
    Err(Error::Timeout)
}

/// Connects and greets the chat as a command-line client.
pub(super) fn connect(chat: &Path) -> Result<(impl Read, impl Write)> {
    let connection = Connection::connect(chat, WAIT).map_err(Error::Connect)?;
    let (mut reader, writer, _closer) = connection.split()?;
    reader.set_timeout(Some(WAIT))?;
    let mut writer = BufWriter::new(writer);
    let hello = ClientMessage::Hello {
        client: ClientKind::Cli,
        revision: REVISION,
        since: None,
        version: VERSION,
        drafts: false,
        auth: false,
        initial_tail: 0,
        lazy_media: false,
        viewed: false,
        reports: false,
        roles: false,
        time_limits: false,
    };
    write_frame(&mut writer, &hello)?;
    writer.flush()?;
    Ok((BufReader::new(reader), writer))
}

/// The chat's next message, before `deadline`.
pub(super) fn next(reader: &mut impl Read, deadline: Instant) -> Result<ServerMessage> {
    if Instant::now() >= deadline {
        return Err(Error::Timeout);
    }
    match read_frame(reader) {
        Ok(Some(message)) => Ok(message),
        Ok(None) => Err(Error::Closed),
        Err(sheprd_chat_protocol::Error::Io(error))
            if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
        {
            Err(Error::Timeout)
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
pub(super) mod tests;
