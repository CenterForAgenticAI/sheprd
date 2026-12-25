//! This computer's agents as the phone apps list them, for Sheprd's Mobile
//! Agent View to draw the same rows: the title, the latest reply, where it
//! runs, and where it stands. The daemon reads them from the home it sends
//! phones, so the two lists cannot tell different stories about an agent
//! whose chat this Sheprd has not opened.
//!
//! What changes with the clock ("3m ago") or on the desktop at once (read
//! marks, favorites) stays out: Sheprd adds it as it draws.

pub mod text;

use super::{favorites::valid_pane, pull_requests::Tone};
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{EntryKind, Permission, Standing, Transcript, excerpt::one_line};
use sheprd_client::protocol::AgentStatus;

/// The most rows one computer sends.
pub const MAX_ROWS: usize = 1024;
/// The longest a row's text may be, in characters: what a host sends is
/// drawn as is.
const MAX_TEXT: usize = 400;
/// The most labels a row shows.
const MAX_LABELS: usize = 8;
/// The longest start of an agent's latest answer a row keeps, in characters.
const MAX_ANSWER: usize = 140;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentRows {
    /// The computer's name, as phones show it.
    #[serde(default)]
    pub computer: String,
    #[serde(default)]
    pub rows: Vec<AgentRow>,
}

/// Where an agent stands, as its row says it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    // keep-sorted start
    /// A question or permission request waits for an answer.
    Asking,
    Failed,
    Idle,
    /// It needs the person, and nothing says why.
    NeedsYou,
    SignIn,
    Starting,
    Working,
    // keep-sorted end
    /// One a newer computer knows.
    #[default]
    #[serde(other)]
    Other,
}

/// What the preview is, when it is not simply the latest reply.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    // keep-sorted start
    /// Why the summary the person asked for could not be written.
    NoSummary,
    /// The summary the person asked for.
    Summary,
    // keep-sorted end
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RowPullRequest {
    pub number: u64,
    pub tone: Tone,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentRow {
    /// Its pane, as favorites name it.
    pub pane: String,
    /// Inline Markdown, unless `terminal`.
    pub title: String,
    /// Inline Markdown, unless `terminal`; absent when nothing was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "is_plain")]
    pub mark: Mark,
    /// Its worktree's name; absent when it would only repeat a generated one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// An agent run in a terminal rather than a chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub terminal: bool,
    #[serde(default)]
    pub state: State,
    /// Its pane's status, which lists are ordered by.
    pub status: AgentStatus,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// What it started that still runs after its turn.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub running: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_started_ms: Option<u64>,
    /// When it last answered, or a terminal's agent last changed state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<RowPullRequest>,
    /// Its branch has commits no pull request carries.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unopened: bool,
    /// The person's labels, the agent's own before its worktree's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

fn is_plain(mark: &Mark) -> bool {
    *mark == Mark::None
}

/// `text` on one line within bounds and without control characters; `None`
/// when blank.
fn bounded(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    Some(one_line(&text, MAX_TEXT)).filter(|line| !line.is_empty())
}

impl AgentRows {
    /// Within bounds: what another computer sent, safe to keep and draw.
    #[must_use]
    pub fn bounded(mut self) -> Self {
        self.computer = bounded(&self.computer).unwrap_or_default();
        self.rows.retain(|row| valid_pane(&row.pane));
        self.rows.truncate(MAX_ROWS);
        for row in &mut self.rows {
            row.title = bounded(&row.title).unwrap_or_default();
            for text in [&mut row.preview, &mut row.place, &mut row.failure] {
                *text = text.as_deref().and_then(bounded);
            }
            let labels = std::mem::take(&mut row.labels);
            row.labels = labels.iter().filter_map(|label| bounded(label)).collect();
            row.labels.truncate(MAX_LABELS);
        }
        self
    }
}

impl AgentRow {
    /// Follows `transcript`, this agent's chat as an app attached to it holds
    /// it, which knows of a turn before the daemon's next answer does.
    pub fn follow(&mut self, transcript: &Transcript) {
        let answered_ms = transcript.last_turn_ended_ms();
        let question = transcript.permissions.first();
        // A summary the person asked for holds until the next answer.
        if question.is_some() || self.mark == Mark::None || answered_ms > self.answered_ms {
            self.mark = Mark::None;
            self.preview = said(question, last_answer(transcript).as_deref());
        }
        self.state = State::of(transcript.standing());
        self.failure = match &transcript.status {
            sheprd_chat_protocol::Status::Failed { message, .. } => bounded(message),
            _ => None,
        };
        self.running = transcript.still_running();
        self.turn_started_ms = transcript.turn.map(|turn| turn.started_ms);
        self.answered_ms = answered_ms.or(self.answered_ms);
        self.status = match self.state {
            State::Asking => AgentStatus::Blocked,
            State::Working => AgentStatus::Working,
            // The pane's report of a turn that this transcript knows ended.
            State::Idle if matches!(self.status, AgentStatus::Blocked | AgentStatus::Working) => {
                AgentStatus::Idle
            }
            _ => self.status,
        };
    }
}

impl State {
    pub(crate) fn of(standing: Standing) -> Self {
        match standing {
            Standing::Starting => Self::Starting,
            Standing::Idle | Standing::Exited => Self::Idle,
            Standing::Working => Self::Working,
            Standing::Asking => Self::Asking,
            Standing::SignIn => Self::SignIn,
            Standing::Failed => Self::Failed,
        }
    }
}

/// The start of the agent's latest answer, on one line.
pub(crate) fn last_answer(transcript: &Transcript) -> Option<String> {
    transcript
        .entries
        .iter()
        .rev()
        .find_map(|entry| match &entry.kind {
            EntryKind::Agent { text } => Some(one_line(
                &crate::reply::without_next_steps(text),
                MAX_ANSWER,
            )),
            _ => None,
        })
}

/// A chat row's preview: the question it waits on, else its latest answer.
pub(crate) fn said(question: Option<&Permission>, answer: Option<&str>) -> Option<String> {
    match question {
        Some(question) => bounded(&question.title),
        None => answer.map(text::row_line).as_deref().and_then(bounded),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
