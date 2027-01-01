//! Commands the person runs from the chat, such as a suggestion that merges
//! a pull request (`sheprd_chat_protocol::run_step`): each runs with `sh` in
//! the chat's folder, apart from the agent, and shows as a tool call whose
//! output follows it. The agent is neither asked nor told.

use std::{
    ffi::OsString,
    io::Read,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, bounded};
use sheprd_chat_protocol::{
    Change, Entry, EntryId, EntryKind, Rejection, Tool, ToolContent, ToolKind, ToolStatus, run_step,
};

use super::{Session, Update, now_ms};
use crate::process::{self, OwnedAgent};

/// The most commands running at once.
const MAX_RUNS: usize = 4;
/// The bytes of output kept: the last ones, where a failure is explained.
const MAX_OUTPUT: usize = 32 * 1024;
/// How long a command may run.
const TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How often running commands are looked at.
const POLL: Duration = Duration::from_millis(100);
/// How often output that grew is shown.
const SHOW: Duration = Duration::from_millis(500);
/// How long output may still arrive once the command ended.
const DRAIN: Duration = Duration::from_secs(1);
/// Standard error joins standard output, in the order written.
const SCRIPT: &str = "exec 2>&1; eval \"$1\"";

#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    cut: bool,
}

impl Output {
    fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() > MAX_OUTPUT {
            self.bytes.drain(..self.bytes.len() - MAX_OUTPUT);
            self.cut = true;
        }
    }

    fn text(&self) -> String {
        let text = String::from_utf8_lossy(&self.bytes);
        let text = text.trim_end();
        if self.cut {
            // The first line kept is likely half of one.
            let whole = text.split_once('\n').map_or(text, |(_, rest)| rest);
            format!("…\n{whole}")
        } else {
            text.to_owned()
        }
    }
}

/// A running command; dropping it stops the command.
struct Run {
    /// How it ended: its exit code, or `None` when a signal ended it.
    done: Receiver<Option<i32>>,
    entry: EntryId,
    output: Arc<Mutex<Output>>,
    process: OwnedAgent,
    shown_at: Instant,
    stop_at: Instant,
    /// The call as the transcript shows it.
    tool: Tool,
}

#[derive(Default)]
pub(super) struct Runs {
    next_poll: Option<Instant>,
    running: Vec<Run>,
}

impl Runs {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.next_poll
    }

    pub(super) fn any(&self) -> bool {
        !self.running.is_empty()
    }
}

type Started = (OwnedAgent, Arc<Mutex<Output>>, Receiver<Option<i32>>);

/// `path` with the folder of `sheprd` last, so a command finds it where only
/// the app's own folder holds it, and the person's own choice still wins.
fn path_with(path: Option<OsString>, sheprd: Option<&Path>) -> Option<String> {
    let folder = sheprd.filter(|program| program.is_absolute())?.parent()?;
    let mut folders: Vec<_> = std::env::split_paths(&path?).collect();
    if folders.iter().any(|known| known == folder) {
        return None;
    }
    folders.push(folder.to_owned());
    std::env::join_paths(folders).ok()?.into_string().ok()
}

fn start(line: &str, cwd: &Path, sheprd: Option<&Path>) -> crate::Result<Started> {
    let args = ["-c", SCRIPT, "sh", line].map(OsString::from);
    let path = path_with(std::env::var_os("PATH"), sheprd);
    let env: Vec<_> = path.iter().map(|path| ("PATH", path.as_str())).collect();
    let spawned = process::spawn(&OsString::from("sh"), &args, &env, cwd)?;
    // Nobody can type an answer: a command that asks reads the end of input.
    drop(spawned.input);
    let owned = spawned.process.owned();
    let output = Arc::new(Mutex::new(Output::default()));
    let (drained, all_read) = bounded(1);
    let (sink, mut source) = (Arc::clone(&output), spawned.output);
    thread::Builder::new()
        .name("chat-run-output".to_owned())
        .spawn(move || {
            let mut buffer = [0; 8 * 1024];
            while let Ok(count) = source.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                sink.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(&buffer[..count]);
            }
            let _ = drained.send(());
        })?;
    let (ended, done) = bounded(1);
    let process = spawned.process;
    thread::Builder::new()
        .name("chat-run-wait".to_owned())
        .spawn(move || {
            let code = process.wait().ok().and_then(|status| status.code());
            let _ = all_read.recv_timeout(DRAIN);
            let _ = ended.send(code);
        })?;
    Ok((owned, output, done))
}

fn content(text: String) -> Vec<ToolContent> {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![ToolContent::Text { text }]
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Runs `line` as the person asked, whatever the agent is doing.
    pub(super) fn run_command(&mut self, line: &str) -> Result<(), Rejection> {
        let line = line.trim();
        if !self.transcript.runs_commands {
            return Err(Rejection::Unsupported);
        }
        if !run_step::valid_line(line) {
            return Err(Rejection::InvalidCommand);
        }
        if self.runs.running.len() >= MAX_RUNS {
            return Err(Rejection::TooManyCommands);
        }
        let started = start(line, &self.config.cwd, self.config.sheprd.as_deref());
        let mut tool = Tool {
            call_id: format!("{}{}", Tool::USER_COMMAND_PREFIX, uuid::Uuid::new_v4()),
            content: Vec::new(),
            kind: ToolKind::Execute,
            locations: Vec::new(),
            parent: None,
            started_ms: Some(now_ms()),
            status: ToolStatus::InProgress,
            title: format!("`{line}`"),
        };
        if let Err(error) = &started {
            tool.status = ToolStatus::Failed;
            tool.content = content(error.to_string());
        }
        let pushed = self.projector.component(EntryKind::Tool(tool.clone()));
        // Pictures shown before it take the id it was made with.
        let pushed = self.pictures_before(pushed);
        let Change::Push { entry } = &pushed else {
            return Err(Rejection::Other);
        };
        let entry = entry.id;
        self.emit(pushed);
        let Ok((process, output, done)) = started else {
            return Ok(());
        };
        let now = Instant::now();
        self.runs.running.push(Run {
            done,
            entry,
            output,
            process,
            shown_at: now,
            stop_at: now + TIME_LIMIT,
            tool,
        });
        self.runs.next_poll = Some(now + POLL);
        Ok(())
    }

    /// Shows what running commands wrote, and how those that ended did.
    pub(super) fn poll_runs(&mut self, now: Instant) {
        if self.runs.next_poll.is_none_or(|at| now < at) {
            return;
        }
        for mut run in std::mem::take(&mut self.runs.running) {
            let ended = run.done.try_recv().ok();
            let late = ended.is_none() && now >= run.stop_at;
            if ended.is_none() && !late && now < run.shown_at + SHOW {
                self.runs.running.push(run);
                continue;
            }
            let mut text = run
                .output
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .text();
            let mut say = |words: String| {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&words);
            };
            match ended {
                Some(Some(0)) => run.tool.status = ToolStatus::Completed,
                Some(code) => {
                    run.tool.status = ToolStatus::Failed;
                    say(code.map_or_else(
                        || "Stopped by a signal".to_owned(),
                        |code| format!("Exit code {code}"),
                    ));
                }
                None if late => {
                    run.tool.status = ToolStatus::Failed;
                    say("Stopped after 30 minutes".to_owned());
                }
                None => {}
            }
            let content = content(text);
            let over = run.tool.status != ToolStatus::InProgress;
            if over || content != run.tool.content {
                run.tool.content = content;
                let change = Change::Replace {
                    entry: Entry {
                        id: run.entry,
                        kind: EntryKind::Tool(run.tool.clone()),
                    },
                };
                // Long chats drop their oldest entries, perhaps this one.
                if self.transcript.entry(run.entry).is_some() {
                    self.emit(change.clone());
                }
                if over {
                    self.observe_tool(&change);
                }
            }
            if over {
                // Stopping waits for the command to go, so not here.
                let process = run.process;
                let _ = thread::Builder::new()
                    .name("chat-run-stop".to_owned())
                    .spawn(move || drop(process));
            } else {
                run.shown_at = now;
                self.runs.running.push(run);
            }
        }
        self.runs.next_poll = self.runs.any().then(|| now + POLL);
        if !self.runs.any() {
            // They kept the conversation in memory.
            self.shelve_later(now);
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
