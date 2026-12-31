//! What the Agent log page shows: the words agents sent, filtered, and grouped
//! by the task they were given.
//!
//! Nothing here was checked by this app, which the page says.

use crate::{
    clock::Clock,
    model::{BrokerSnapshot, THIS_COMPUTER_LABEL},
    overview::{Place, Who},
};
use chrono::TimeZone;
use sheprd_machine_broker::agent_log::prompt::{Server, setup};
use sheprd_machine_broker_client::{
    paths,
    protocol::{
        AgentLog, LogComputer, LogEntry, LogLevel, LogLink, MAX_LOG_LIMIT, validate_ssh_host,
    },
};
use std::path::Path;

const SECOND_MS: u64 = 1000;
const MINUTE_MS: u64 = 60 * SECOND_MS;
/// An agent that has not said how a command went after this long likely never
/// will: it was stopped, or forgot.
const FORGOTTEN_MS: u64 = 60 * MINUTE_MS;
/// A report this short fits in the list beside `Done`.
const SHORT_REPORT_CHARS: usize = 12;
/// What a job without a name is listed as.
pub const NO_TASK: &str = "No task given";

/// The log and the computers that write to it, as the worker last read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub log: AgentLog,
    pub computers: Vec<LogComputer>,
    /// How far back this was read, as [`View::reach`].
    pub reach: usize,
    /// Why the last read failed. The entries are from the one before it.
    pub trouble: Option<String>,
}

/// What a page asks the worker to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// This level and those above it.
    pub level: Option<LogLevel>,
    /// How many of the newest entries.
    pub reach: usize,
}

impl Default for View {
    fn default() -> Self {
        Self {
            level: None,
            reach: MAX_LOG_LIMIT as usize,
        }
    }
}

/// Which entries the person wants to see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// This level and those above it.
    pub level: Option<LogLevel>,
    /// An agent's name.
    pub agent: Option<String>,
    /// Where commands ran.
    pub host: Option<String>,
    pub search: String,
}

impl Filter {
    pub fn is_on(&self) -> bool {
        *self != Self::default()
    }

    fn lets(&self, entry: &LogEntry, words: &[String]) -> bool {
        self.level.is_none_or(|level| entry.note.level >= level)
            && self
                .agent
                .as_ref()
                .is_none_or(|agent| *agent == entry.owner.label)
            && self
                .host
                .as_ref()
                .is_none_or(|host| ran_on(entry).as_ref() == Some(host))
            && words.iter().all(|word| has(entry, word))
    }
}

/// Whether any of what the page shows about `entry` contains `word`, which is
/// in lower case.
fn has(entry: &LogEntry, word: &str) -> bool {
    let context = entry.owner.context.as_deref();
    let ran_on = ran_on(entry);
    [
        Some(entry.owner.label.as_str()),
        Some(entry.note.message.as_str()),
        entry.note.command.as_deref(),
        entry.note.folder.as_deref(),
        entry.note.task.as_deref(),
        entry.sent_from.as_deref(),
        ran_on.as_deref(),
        context.map(|context| context.project.as_str()),
        context.and_then(|context| context.worktree.as_deref()),
        entry
            .result
            .as_ref()
            .and_then(|result| result.message.as_deref()),
    ]
    .into_iter()
    .flatten()
    .any(|text| text.to_lowercase().contains(word))
}

/// The computer the agent says the command ran on. An agent that says
/// "localhost" means the one it sent this from.
fn ran_on(entry: &LogEntry) -> Option<String> {
    let host = entry.note.host.as_deref()?;
    Some(
        if ["localhost", "127.0.0.1", "::1"].contains(&host.to_ascii_lowercase().as_str()) {
            entry
                .sent_from
                .clone()
                .unwrap_or_else(|| THIS_COMPUTER_LABEL.to_owned())
        } else {
            host.to_owned()
        },
    )
}

/// How a command went, as far as its agent said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Words without a command.
    Note,
    Running,
    Done,
    Failed {
        exit_code: Option<i32>,
    },
    /// The agent never said.
    NoResult,
}

/// One entry, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: i64,
    pub at_ms: u64,
    pub finished_ms: Option<u64>,
    pub who: Who,
    /// The computer it was sent from, when that is not this one.
    pub sent_from: Option<String>,
    pub ran_on: Option<String>,
    pub level: LogLevel,
    pub message: String,
    pub command: Option<String>,
    pub task: Option<String>,
    pub folder: Option<String>,
    pub status: Status,
    /// What the agent said afterwards.
    pub said: Option<String>,
}

impl Row {
    fn new(entry: &LogEntry, now_ms: u64) -> Self {
        let status = match &entry.result {
            Some(result) if result.ok => Status::Done,
            Some(result) => Status::Failed {
                exit_code: result.exit_code,
            },
            None if entry.note.command.is_none() => Status::Note,
            None if now_ms.saturating_sub(entry.at_ms) < FORGOTTEN_MS => Status::Running,
            None => Status::NoResult,
        };
        Self {
            id: entry.id,
            at_ms: entry.at_ms,
            finished_ms: entry.finished_ms,
            who: Who::new(&entry.owner, false),
            sent_from: entry.sent_from.clone(),
            ran_on: ran_on(entry),
            level: entry.note.level,
            message: entry.note.message.clone(),
            command: entry.note.command.clone(),
            task: entry.note.task.clone(),
            folder: entry.note.folder.clone(),
            status,
            said: entry
                .result
                .as_ref()
                .and_then(|result| result.message.clone()),
        }
    }

    pub fn is_destructive(&self) -> bool {
        self.level == LogLevel::Destructive
    }

    /// Who sent it, in the narrow column beside their logo: the worktree says
    /// more than one more "Claude Code".
    pub fn sender(&self) -> &str {
        match &self.who.place {
            Some(Place {
                worktree: Some(worktree),
                ..
            }) => worktree,
            Some(place) => &place.project,
            None => &self.who.name,
        }
    }

    /// The command on one line, or the words of a note.
    pub fn line(&self) -> String {
        let text = self.command.as_ref().unwrap_or(&self.message);
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// `Running`, `Done · 214 GB`, `Failed · exit 1`, or `No result`.
    pub fn outcome(&self) -> Option<String> {
        Some(match &self.status {
            Status::Note => return None,
            Status::Running => "Running".to_owned(),
            Status::NoResult => "No result".to_owned(),
            Status::Failed {
                exit_code: Some(code),
            } => format!("Failed · exit {code}"),
            Status::Failed { exit_code: None } => "Failed".to_owned(),
            Status::Done => match &self.said {
                Some(said)
                    if said.chars().count() <= SHORT_REPORT_CHARS && !said.contains('\n') =>
                {
                    format!("Done · {said}")
                }
                _ => "Done".to_owned(),
            },
        })
    }

    /// `14:27:08, before running`, for the details.
    pub fn logged<Tz: TimeZone>(&self, clock: &Clock<Tz>, now_ms: u64) -> String {
        let at = clock.precise(self.at_ms, now_ms);
        if self.command.is_some() {
            format!("{at}, before running")
        } else {
            at
        }
    }

    /// `14:27:09, after 1 s`.
    pub fn finished<Tz: TimeZone>(&self, clock: &Clock<Tz>, now_ms: u64) -> Option<String> {
        let at = self.finished_ms?;
        Some(format!(
            "{}, after {}",
            clock.precise(at, now_ms),
            lasted(at.saturating_sub(self.at_ms))
        ))
    }
}

/// `1 s`, `4 min`, or `2 h 5 min`.
fn lasted(ms: u64) -> String {
    let (seconds, minutes) = (ms.div_ceil(SECOND_MS), ms / MINUTE_MS);
    match minutes {
        0 if seconds < 60 => format!("{seconds} s"),
        0..=59 => format!("{} min", minutes.max(1)),
        _ if minutes.is_multiple_of(60) => format!("{} h", minutes / 60),
        _ => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}

/// The entries `filter` lets through, newest first, and how many there are
/// beyond the first `limit`.
pub fn rows(log: &AgentLog, filter: &Filter, limit: usize, now_ms: u64) -> (Vec<Row>, usize) {
    let words: Vec<String> = filter
        .search
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut rows = Vec::new();
    let mut more = 0;
    for entry in log
        .entries
        .iter()
        .filter(|entry| filter.lets(entry, &words))
    {
        if rows.len() < limit {
            rows.push(Row::new(entry, now_ms));
        } else {
            more += 1;
        }
    }
    (rows, more)
}

/// The entry with this ID, whatever the filter hides.
pub fn row(log: &AgentLog, id: i64, now_ms: u64) -> Option<Row> {
    log.entries
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| Row::new(entry, now_ms))
}

/// Everyone who sent something, by name.
pub fn agents(log: &AgentLog) -> Vec<String> {
    listed(log.entries.iter().map(|entry| entry.owner.label.clone()))
}

/// Every computer a command ran on.
pub fn hosts(log: &AgentLog) -> Vec<String> {
    listed(log.entries.iter().filter_map(ran_on))
}

fn listed(names: impl Iterator<Item = String>) -> Vec<String> {
    names
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// What one agent did for one task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    /// `Claude · infra / disk-cleanup`.
    pub detail: String,
    pub icon: &'static str,
    pub destructive: usize,
    pub rows: Vec<Row>,
}

/// `rows` by task, the last one worked on first.
pub fn groups(rows: Vec<Row>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for row in rows {
        let title = row.task.clone().unwrap_or_else(|| NO_TASK.to_owned());
        let detail = match &row.who.place {
            Some(place) => format!("{} · {}", row.who.name, place.label()),
            None => row.who.name.clone(),
        };
        let destructive = usize::from(row.is_destructive());
        match groups
            .iter_mut()
            .find(|group| group.title == title && group.detail == detail)
        {
            Some(group) => {
                group.destructive += destructive;
                group.rows.push(row);
            }
            None => groups.push(Group {
                title,
                detail,
                icon: row.who.icon,
                destructive,
                rows: vec![row],
            }),
        }
    }
    groups
}

/// The prompt for an agent on this Mac.
pub fn prompt_here(program: &str, socket: &Path) -> String {
    let usual = paths::default_socket_path().is_ok_and(|usual| usual == socket);
    setup(&Server::Here {
        program,
        socket: (!usual).then_some(socket.to_string_lossy()).as_deref(),
    })
}

impl BrokerSnapshot {
    pub fn log_prompt(&self) -> String {
        prompt_here(&self.broker_bin_path, Path::new(&self.socket_display))
    }
}

/// Why agents on `host` cannot be set up, once something is typed.
pub fn host_problem(host: &str) -> Option<&'static str> {
    (!host.is_empty() && validate_ssh_host(host).is_err())
        .then_some("Enter one SSH host, such as server or me@server.")
}

/// How the connection to a computer is, in a few words.
pub fn link(computer: &LogComputer) -> String {
    match &computer.link {
        LogLink::Connecting => "Connecting…".to_owned(),
        LogLink::Connected => "Connected".to_owned(),
        LogLink::Failed { reason } => reason.clone(),
    }
}

#[cfg(test)]
mod tests;
