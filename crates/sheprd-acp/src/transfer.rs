//! `sheprd-acp chat-state|chat-export|chat-import|chat-moved|chat-tell`: what Teleport
//! runs on each host to carry a chat with its history. The agent's own session
//! travels apart from this, in the agent's storage format.

mod tell;

use std::{
    ffi::OsString,
    io::{self, Write as _},
    path::PathBuf,
    time::Instant,
};

use anyhow::Context as _;
use sheprd_chat_protocol::{
    CommandId, EndpointId, ServerMessage,
    thread::{
        self, ThreadId,
        transfer::{self, Live},
    },
};

use crate::{cli, rail_mcp};

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Command {
    /// Print what the live chat at this endpoint says of itself.
    State(EndpointId),
    /// Write a kept thread to standard output.
    Export(ThreadId),
    /// Keep this thread, on standard input, for a chat in this folder.
    Import(ThreadId, PathBuf),
    /// Tell the live chat at this endpoint that it goes on on another
    /// computer, just before it is closed here.
    Moved(EndpointId),
    /// Tell the live chat at this endpoint the move news on standard input,
    /// once for this id.
    Tell(EndpointId, CommandId),
}

pub(crate) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Command, cli::Error> {
    let name = args.next();
    let mut value = |name| {
        args.next()
            .ok_or(cli::Error::MissingValue(name))?
            .into_string()
            .map_err(|_| cli::Error::NotUtf8(name))
    };
    let command = match name.as_deref().and_then(|name| name.to_str()) {
        Some("chat-state") => {
            let id = value("ENDPOINT")?;
            Command::State(id.parse().map_err(|_| cli::Error::InvalidEndpoint(id))?)
        }
        Some("chat-export") => {
            let id = value("THREAD")?;
            Command::Export(id.parse().map_err(|_| cli::Error::InvalidThread(id))?)
        }
        Some("chat-moved") => {
            let id = value("ENDPOINT")?;
            Command::Moved(id.parse().map_err(|_| cli::Error::InvalidEndpoint(id))?)
        }
        Some("chat-tell") => {
            let endpoint = value("ENDPOINT")?;
            let endpoint = endpoint
                .parse()
                .map_err(|_| cli::Error::InvalidEndpoint(endpoint))?;
            let id = value("ID")?;
            let id = id.parse().map_err(|_| cli::Error::InvalidCommandId(id))?;
            Command::Tell(endpoint, CommandId(id))
        }
        _ => {
            let id = value("THREAD")?;
            let id = id.parse().map_err(|_| cli::Error::InvalidThread(id))?;
            Command::Import(id, value("FOLDER")?.into())
        }
    };
    match args.next() {
        Some(extra) => Err(cli::Error::UnknownOption(extra)),
        None => Ok(command),
    }
}

pub(crate) fn run(command: Command) -> anyhow::Result<()> {
    let dir = thread::threads_dir().context("no thread directory")?;
    match command {
        Command::State(endpoint) => {
            let mut out = io::stdout().lock();
            serde_json::to_writer(&mut out, &state(&endpoint, &dir)?)?;
            writeln!(out)?;
            Ok(())
        }
        Command::Export(id) => {
            transfer::export(&dir, id, io::BufWriter::new(io::stdout().lock()))?;
            Ok(())
        }
        Command::Import(id, cwd) => {
            // The chat finds its own folder canonical, as its records do.
            let cwd = cwd.canonicalize().context("the chat's folder is missing")?;
            transfer::import(&dir, id, &cwd, io::stdin().lock())?;
            Ok(())
        }
        Command::Moved(endpoint) => tell::moved(&endpoint),
        Command::Tell(endpoint, id) => tell::run(&endpoint, id, io::stdin().lock()),
    }
}

fn state(endpoint: &EndpointId, dir: &std::path::Path) -> anyhow::Result<Live> {
    let address =
        sheprd_chat_protocol::endpoint_address(endpoint).context("no chat socket directory")?;
    let (mut reader, _writer) = rail_mcp::connect(&address).map_err(anyhow::Error::msg)?;
    let deadline = Instant::now() + rail_mcp::WAIT;
    loop {
        match rail_mcp::next_message(&mut reader, deadline).map_err(anyhow::Error::msg)? {
            ServerMessage::Snapshot { transcript, .. } => {
                return Ok(Live::of(&transcript, dir));
            }
            ServerMessage::Bye { .. } => anyhow::bail!("the chat refused the connection"),
            _ => {}
        }
    }
}
