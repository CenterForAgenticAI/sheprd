//! Sheprd chats in a teleported workspace. A chat is `sheprd-acp` in front
//! of an agent it runs itself, so no terminal reports that agent's session:
//! the chat does, at the endpoint its terminal is labelled with. Its thread
//! (the record and transcript every client shows) moves beside the agent's
//! own session, and the destination's `sheprd-acp` resumes both.

use super::{
    core::Terminal,
    error::{Error, Result, Step, decode},
    host::{Host, TRANSFER_IDLE, TRANSFER_OUTPUT},
    job::Place,
    launch::{AgentKind, remap, rewrite_json_paths},
    sessions::{Route, move_session},
    snapshot::{Pane, ProcessInfo, SessionKind, SnapshotResult},
    terminals,
};
use sheprd_backend::TerminalBackend;
use sheprd_chat_protocol::{
    Agent, CommandId, EndpointId, EntryId, MoveNews, PiProgram, TOKEN,
    thread::{ThreadId, transfer::Live},
};
use sheprd_client::{ScriptLimits, herdr::sessions::reference, shell_quote};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// How long a resumed chat may take to load its session and settle: longer
/// than a terminal agent, since some agents start through `npx`.
const RESUME_WAIT: Duration = Duration::from_secs(60);
const RESUME_POLL: Duration = Duration::from_millis(300);

/// Where `sheprd-acp` is installed, after this app's own and `PATH`.
const PROGRAM_DIRS: &[&str] = &[
    "$HOME/.herdr/bin",
    "$HOME/.cargo/bin",
    "$HOME/.local/bin",
    "$HOME/.local/share/herdr-remote-control/bin/*",
    "$HOME/Applications/Sheprd.app/Contents/MacOS",
    "/Applications/Sheprd.app/Contents/MacOS",
];

/// A chat as the review found it. The conversation may go on afterwards; it
/// stays the same chat while all of this does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    pub agent: Agent,
    endpoint: EndpointId,
    launch: Launch,
    session: Option<String>,
    /// None before the first prompt.
    thread: Option<ThreadId>,
}

/// What of the chat's command line starts it the same way again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Launch {
    adapter: bool,
    agent: Agent,
    /// The agent's own arguments, after `--`.
    args: Vec<String>,
    /// The names of the MCP servers it was given with `--mcp-server`. Their
    /// commands and secrets are this computer's, so they do not move; the
    /// review names them.
    tools: Vec<String>,
}

impl Launch {
    /// Reads `argv`; `None` when it is not a chat with a built-in agent.
    fn read(argv: &[String]) -> Option<Self> {
        let (program, options) = argv.split_first()?;
        let name = program.rsplit('/').next()?;
        if !matches!(name, "sheprd-acp" | "herdr-acp") {
            return None;
        }
        // Subcommands that show another program's conversation.
        if matches!(
            options.first().map(String::as_str),
            Some("mirror" | "observe" | "t3")
        ) {
            return None;
        }
        let split = options.iter().position(|arg| arg == "--");
        let (options, args) = match split {
            Some(at) => (&options[..at], &options[at + 1..]),
            None => (options, &[][..]),
        };
        let mut agent = None;
        let mut tools = Vec::new();
        let mut words = options.iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                // These take a value that may itself be an agent's name.
                "--brief-from" | "--name" => drop(words.next()),
                "--mcp-server" => tools.push(server_name(words.next())),
                word => agent = agent.or_else(|| word.parse::<Agent>().ok()),
            }
        }
        Some(Self {
            adapter: options.iter().any(|word| word == "--acp"),
            agent: agent?,
            args: args.to_vec(),
            tools,
        })
    }
}

/// The name in a `--mcp-server` value, or the option's own when it has none.
fn server_name(value: Option<&String>) -> String {
    value
        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
        .and_then(|server| server.get("name")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "--mcp-server".to_owned())
}

impl Chat {
    fn new(endpoint: EndpointId, mut launch: Launch, live: &Live) -> Self {
        let agent = live.agent.unwrap_or(launch.agent);
        // They move whole, and the review shows them: a flag or value left
        // out could be what restricts the agent. One that opens another
        // session fails the check of the resumed chat.
        if agent != launch.agent {
            // The chat has switched since: these were another agent's.
            launch.args.clear();
        }
        Self {
            agent,
            endpoint,
            launch,
            session: live.session.clone(),
            thread: live.thread,
        }
    }

    /// What the chat needs on the destination: one program of each group.
    /// Any pi build runs a native Pi chat, and its `sheprd-acp` picks. An
    /// `--acp` chat runs an adapter, which starts the agent's own program.
    fn needs(&self) -> Vec<Vec<&'static str>> {
        let own = vec![self.program()];
        if self.launch.adapter {
            let adapters = self.agent.candidates().iter();
            vec![own, adapters.map(|(program, _)| *program).collect()]
        } else if self.agent == Agent::Pi {
            vec![PiProgram::ALL.iter().map(|build| build.name()).collect()]
        } else {
            vec![own]
        }
    }

    /// The programs to look for on the destination, to tell what is
    /// [`Self::missing`].
    pub(super) fn programs(&self) -> Vec<&'static str> {
        self.needs().concat()
    }

    /// The first program the chat needs that the destination lacks, named
    /// by the one preferred when several would do.
    pub(super) fn missing(&self, has: impl Fn(&str) -> bool) -> Option<&'static str> {
        self.needs()
            .into_iter()
            .find(|any| !any.iter().any(|program| has(program)))
            .and_then(|any| any.first().copied())
    }

    /// The agent's own program, which names it.
    pub(super) fn program(&self) -> &'static str {
        match self.kind() {
            Some(kind) => kind.binary(),
            None => self
                .agent
                .candidates()
                .first()
                .map_or(self.agent.name(), |(program, _)| program),
        }
    }

    pub(super) fn endpoint(&self) -> &EndpointId {
        &self.endpoint
    }

    /// Whether anything was said in it.
    pub(super) fn has_history(&self) -> bool {
        self.thread.is_some()
    }

    /// The arguments its agent starts with again, for the review.
    pub fn arguments(&self) -> &[String] {
        &self.launch.args
    }

    /// The MCP servers given to this chat alone, which stay behind.
    pub fn tools(&self) -> &[String] {
        &self.launch.tools
    }

    fn kind(&self) -> Option<AgentKind> {
        AgentKind::parse(self.agent.name()).filter(|kind| kind.carries())
    }

    fn resumable(&self) -> Option<(AgentKind, &str, ThreadId)> {
        Some((self.kind()?, self.session.as_deref()?, self.thread?))
    }

    /// Whether its history can move: it has some, and Teleport knows where
    /// its agent keeps sessions.
    pub(super) fn carries(&self) -> bool {
        self.resumable().is_some()
    }

    /// The command line that goes on with the chat in `program`, or starts
    /// a new one when it has nothing to `resume`.
    fn argv(&self, program: String, resume: bool, from: &str, to: &str) -> Vec<String> {
        let mut argv = vec![program];
        if resume && let Some((_, session, thread)) = self.resumable() {
            argv.extend(["--resume".into(), session.into()]);
            argv.extend(["--thread".into(), thread.to_string()]);
        }
        if self.launch.adapter {
            argv.push("--acp".into());
        }
        argv.push(self.agent.name().into());
        if !self.launch.args.is_empty() {
            argv.push("--".into());
            argv.extend(self.launch.args.iter().map(|arg| moved(arg, from, to)));
        }
        argv
    }
}

/// `arg`, or the path in it, under the destination's checkout.
fn moved(arg: &str, from: &str, to: &str) -> String {
    if let Some((name, value)) = arg.split_once('=')
        && name.starts_with('-')
        && let Some(value) = remap(value, from, to)
    {
        return format!("{name}={value}");
    }
    remap(arg, from, to).unwrap_or_else(|| arg.to_owned())
}

/// The subcommand of a `sheprd-acp` that can carry chats, and the later one
/// of those that can also tell a chat how an automatic move ended.
const CARRIES: &str = "chat-import";
const TELLS: &str = "chat-tell";
/// The subcommand of one that can tell a chat that it goes on elsewhere.
const LEAVES: &str = "chat-moved";

/// Finds this host's `sheprd-acp` that knows the subcommand `able` and runs
/// `command` with it as `$chat`; exits 127 without one.
fn with_program(host: &Host, able: &str, command: &str) -> String {
    let dirs: String = PROGRAM_DIRS
        .iter()
        // A test host has only what its own home holds.
        .filter(|dir| !cfg!(test) || !dir.starts_with("/Applications"))
        // A `*` is the shell's to expand, so it stays out of the quotes.
        .map(|dir| format!(" \"{}/sheprd-acp\"", dir.replace('*', "\"*\"")))
        .collect();
    format!(
        "( {exports}for chat in {bundled} \"$(command -v sheprd-acp 2>/dev/null)\"{dirs}; do\n\
         [ -x \"$chat\" ] || continue\n\
         if \"$chat\" --help </dev/null 2>/dev/null | grep -F {able} >/dev/null; then\n\
         {command}\n\
         fi\n\
         done\n\
         exit 127\n)\n",
        exports = host.core_exports(),
        bundled = host.bundled_chat_program(),
    )
}

/// Runs `$chat ARGS` on `place`, feeding it `input`.
fn call(
    place: &Place,
    step: Step,
    command: &str,
    input: &[u8],
    cancelled: &AtomicBool,
) -> Result<Vec<u8>> {
    call_able(place, step, CARRIES, command, input, cancelled)
}

fn call_able(
    place: &Place,
    step: Step,
    able: &str,
    command: &str,
    input: &[u8],
    cancelled: &AtomicBool,
) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    let limits = ScriptLimits {
        output: TRANSFER_OUTPUT,
        idle: TRANSFER_IDLE,
    };
    let body = with_program(&place.host, able, command);
    match place
        .host
        .run(step, &body, input, &mut output, limits, cancelled)
    {
        Ok(_) => Ok(output),
        Err(Error::Script {
            source: sheprd_client::Error::ScriptExit { status, .. },
            ..
        }) if status.code() == Some(127) => Err(Error::ChatProgramMissing {
            host: place.label.clone(),
        }),
        Err(error) => Err(error),
    }
}

/// The path of `place`'s `sheprd-acp`, once it is known to carry chats.
pub(super) fn program(place: &Place, step: Step, cancelled: &AtomicBool) -> Result<String> {
    let output = call(place, step, "printf '%s' \"$chat\"; exit 0", &[], cancelled)?;
    String::from_utf8(output)
        .ok()
        .filter(|path| path.starts_with('/') && !path.chars().any(char::is_control))
        .ok_or_else(|| Error::ChatProgramMissing {
            host: place.label.clone(),
        })
}

/// Fails unless `place` has a `sheprd-acp` that can tell a chat how an
/// automatic move ended.
pub(super) fn teller(place: &Place, cancelled: &AtomicBool) -> Result<()> {
    call_able(place, Step::Discover, TELLS, "exit 0", &[], cancelled).map(drop)
}

/// Tells the chat at `endpoint` the news, once for `id`.
pub(super) fn tell(
    place: &Place,
    endpoint: &EndpointId,
    id: CommandId,
    news: &MoveNews,
    cancelled: &AtomicBool,
) -> Result<()> {
    let input = serde_json::to_vec(news).map_err(decode(Step::Launch))?;
    let command = format!(
        "exec \"$chat\" {TELLS} {} {}",
        shell_quote(endpoint.as_str()),
        id.0
    );
    call_able(place, Step::Launch, TELLS, &command, &input, cancelled).map(drop)
}

/// Tells the chat at `endpoint` that it goes on on another computer, so that
/// the chat that started it does not take its end here for its closing. An
/// older `sheprd-acp` cannot, which costs nothing else.
pub(super) fn leave(place: &Place, endpoint: &EndpointId, cancelled: &AtomicBool) {
    let command = format!("exec \"$chat\" {LEAVES} {}", shell_quote(endpoint.as_str()));
    if let Err(error) = call_able(place, Step::Launch, LEAVES, &command, &[], cancelled) {
        tracing::debug!(%error, "a chat that moved did not take that it did");
    }
}

pub(super) fn live(
    place: &Place,
    step: Step,
    endpoint: &EndpointId,
    cancelled: &AtomicBool,
) -> Result<Live> {
    let command = format!(
        "exec \"$chat\" chat-state {}",
        shell_quote(endpoint.as_str())
    );
    let output = call(place, step, &command, &[], cancelled)?;
    serde_json::from_slice(&output).map_err(decode(step))
}

fn read(
    place: &Place,
    endpoint: Option<&String>,
    argv: &[String],
    joined: bool,
    cancelled: &AtomicBool,
) -> Result<Option<(Chat, Live)>> {
    // A label outlives a chat that was killed, so its program must run too.
    let Some(launch) = Launch::read(argv) else {
        return Ok(None);
    };
    let Some(endpoint) = endpoint.and_then(|id| id.parse::<EndpointId>().ok()) else {
        return Ok(None);
    };
    // Cut apart wrongly, they could restrict the agent less than here.
    if joined && !launch.args.is_empty() {
        return Err(Error::ArgumentsJoined {
            program: launch.agent.name().to_owned(),
            host: place.label.clone(),
        });
    }
    let live = live(place, Step::Review, &endpoint, cancelled)?;
    Ok(Some((Chat::new(endpoint, launch, &live), live)))
}

/// The chat in a Herdr 1 pane, if it runs one.
pub(super) fn in_pane(
    place: &Place,
    pane: &Pane,
    process: &ProcessInfo,
    cancelled: &AtomicBool,
) -> Result<Option<(Chat, Live)>> {
    let argv = process
        .foreground_job()
        .map(|job| job.argv.as_slice())
        .unwrap_or_default();
    read(place, pane.tokens.get(TOKEN), argv, false, cancelled)
}

/// The chat in a Herdr 2 or tmux terminal, if it runs one.
pub(super) fn in_terminal(
    place: &Place,
    terminal: &Terminal,
    cancelled: &AtomicBool,
) -> Result<Option<(Chat, Live)>> {
    let Some(front) = &terminal.foreground else {
        return Ok(None);
    };
    read(
        place,
        terminal.labels.get(TOKEN),
        &front.argv,
        front.joined,
        cancelled,
    )
}

/// Checks that `pane` still runs `expected`, idle, and, given `copied`, that
/// nothing was said since the copy was made. Returns its newest entry.
pub(super) fn confirm(
    place: &Place,
    backend: TerminalBackend,
    pane: &str,
    expected: &Chat,
    copied: Option<Option<EntryId>>,
    cancelled: &AtomicBool,
) -> Result<Option<EntryId>> {
    let host = &place.host;
    let found = if backend == TerminalBackend::Herdr {
        let snapshot: SnapshotResult = host.herdr(Step::Review, &["api", "snapshot"], cancelled)?;
        let ids = [pane.to_owned()];
        let processes = super::job::plan::process_infos(host, &ids, cancelled)?;
        match (snapshot.snapshot.pane(pane), processes.get(pane)) {
            (Some(pane), Some(process)) => in_pane(place, pane, process, cancelled)?,
            _ => None,
        }
    } else {
        match terminals::list(host, &[pane.to_owned()], cancelled)?.get(pane) {
            Some(terminal) => in_terminal(place, terminal, cancelled)?,
            None => None,
        }
    };
    let (chat, live) = found.ok_or(Error::SourceSessionChanged)?;
    if !live.idle {
        return Err(Error::SessionAgentWorking);
    }
    if chat != *expected || copied.is_some_and(|last| last != live.last) {
        return Err(Error::SourceSessionChanged);
    }
    Ok(live.last)
}

/// Copies the chat's agent session and thread along `route`, and returns the
/// command line that resumes them there.
pub(super) fn carry(
    chat: &Chat,
    source: &Place,
    destination: &Place,
    route: &Route<'_>,
    cancelled: &AtomicBool,
) -> Result<Vec<String>> {
    let (kind, session, thread) = chat.resumable().ok_or(Error::SourceSessionChanged)?;
    let program = program(destination, Step::Sessions, cancelled)?;
    let session = reference(kind, SessionKind::Id, session.to_owned())
        .map_err(|_| Error::SourceSessionChanged)?;
    let export = format!("exec \"$chat\" chat-export {thread}");
    let packed = call(source, Step::Sessions, &export, &[], cancelled)?;
    let import = format!(
        "exec \"$chat\" chat-import {thread} {}",
        shell_quote(route.cwd)
    );
    let packed = repack(packed, route.from, route.to);
    // First, since it is refused while a chat there holds the thread: that
    // chat's agent must not find its session replaced under it.
    call(destination, Step::Sessions, &import, &packed, cancelled)?;
    move_session(kind, &session, route, cancelled)?;
    Ok(chat.argv(program, true, route.from, route.to))
}

/// The packed thread with the checkout's path moved in its transcript. The
/// first line, its record, gets its folder from the import.
fn repack(packed: Vec<u8>, from: &str, to: &str) -> Vec<u8> {
    let Some(end) = packed.iter().position(|&byte| byte == b'\n') else {
        return packed;
    };
    let (record, transcript) = packed.split_at(end + 1);
    let mut moved = record.to_vec();
    moved.extend(rewrite_json_paths(transcript, from, to));
    moved
}

/// The command line that starts a chat like this one afresh.
pub(super) fn start(
    chat: &Chat,
    destination: &Place,
    from: &str,
    to: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<String>> {
    let program = program(destination, Step::Launch, cancelled)?;
    Ok(chat.argv(program, false, from, to))
}

/// Waits until the chat in `pane` of `place` holds `chat`'s session and
/// thread and is ready for a prompt, and returns its endpoint there. Typing
/// its command is no proof of that.
pub(super) fn wait(
    place: &Place,
    backend: TerminalBackend,
    pane: &str,
    chat: &Chat,
    cancelled: &AtomicBool,
) -> Result<EndpointId> {
    let deadline = Instant::now() + RESUME_WAIT;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if let Some(endpoint) = resumed(place, backend, pane, chat, cancelled)? {
            return Ok(endpoint);
        }
        if Instant::now() >= deadline {
            return Err(Error::SessionResumeUnconfirmed {
                program: chat.program(),
                host: place.label.clone(),
            });
        }
        std::thread::sleep(RESUME_POLL);
    }
}

fn resumed(
    place: &Place,
    backend: TerminalBackend,
    pane: &str,
    chat: &Chat,
    cancelled: &AtomicBool,
) -> Result<Option<EndpointId>> {
    let endpoint = if backend == TerminalBackend::Herdr {
        let snapshot: SnapshotResult =
            place
                .host
                .herdr(Step::Launch, &["api", "snapshot"], cancelled)?;
        snapshot
            .snapshot
            .pane(pane)
            .and_then(|pane| pane.tokens.get(TOKEN).cloned())
    } else {
        terminals::list(&place.host, &[pane.to_owned()], cancelled)?
            .get(pane)
            .and_then(|terminal| terminal.labels.get(TOKEN).cloned())
    };
    let Some(endpoint) = endpoint.and_then(|id| id.parse::<EndpointId>().ok()) else {
        return Ok(None);
    };
    match live(place, Step::Launch, &endpoint, cancelled) {
        Ok(live) => Ok(
            (live.idle && live.session == chat.session && live.thread == chat.thread)
                .then_some(endpoint),
        ),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        // It may not listen yet; the deadline bounds how long.
        Err(_) => Ok(None),
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used)]
mod tests;
