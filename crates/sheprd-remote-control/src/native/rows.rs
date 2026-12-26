//! This computer's home as rows for Sheprd's Mobile Agent View
//! (`control::agent_rows`), by the rules the phone apps read a home with:
//! `RowText` and `ChatStatusLine` on iOS, `ChatRowStatus` on Android.

use super::model::{Chat, ChatSummary, Home, Terminal, Workspace};
use crate::{
    control::agent_rows::{AgentRow, AgentRows, Mark, RowPullRequest, State, said},
    hub::RowSummary,
};
use sheprd_chat_protocol::{Standing, Status};
use sheprd_client::protocol::AgentStatus;
use std::collections::HashSet;

impl Home {
    pub(crate) fn agent_rows(&self) -> AgentRows {
        let rows = self.workspaces.iter().flat_map(|workspace| {
            let chats = workspace.chats.iter().map(|row| chat(workspace, row));
            let terminals = workspace
                .terminals
                .iter()
                .filter_map(|tab| terminal(workspace, tab));
            chats.chain(terminals)
        });
        AgentRows {
            computer: self.computer.clone(),
            rows: rows.collect(),
        }
        .bounded()
    }
}

/// The workspace's name, unless it is a checkout's own generated one.
fn place(workspace: &Workspace) -> Option<String> {
    let linked = workspace
        .worktree
        .as_ref()
        .is_none_or(|tree| tree.is_linked_worktree);
    let name = workspace.label.rsplit('/').next().unwrap_or_default();
    (linked || !generated(name)).then(|| workspace.label.clone())
}

/// Whether `name` is one Sheprd makes up: `calm-star-85bf`, with or without
/// `worktree-` before it.
fn generated(name: &str) -> bool {
    let name = name.strip_prefix("worktree-").unwrap_or(name);
    let word = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase());
    match name.split('-').collect::<Vec<_>>().as_slice() {
        [first, second, tail] => {
            word(first)
                && word(second)
                && tail.len() == 4
                && tail
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        }
        _ => false,
    }
}

fn chat(workspace: &Workspace, chat: &Chat) -> AgentRow {
    let summary = chat.summary.as_ref();
    let (mark, preview) = preview(chat);
    AgentRow {
        pane: chat.pane.clone(),
        title: title(chat),
        preview,
        mark,
        state: state(chat),
        status: chat.status,
        failure: summary.and_then(|summary| match &summary.status {
            Status::Failed { message, .. } => Some(message.clone()),
            _ => None,
        }),
        running: summary.map_or(0, |summary| summary.running),
        turn_started_ms: summary.and_then(|summary| summary.turn_started_ms),
        answered_ms: summary.and_then(|summary| summary.last_turn_ended_ms),
        terminal: false,
        place: place(workspace),
        pull_request: pull_request(workspace),
        unopened: workspace.unopened_commits.is_some(),
        labels: labels(workspace, &chat.labels),
    }
}

fn terminal(workspace: &Workspace, tab: &Terminal) -> Option<AgentRow> {
    let agent = tab.agent.as_ref()?;
    Some(AgentRow {
        pane: agent.pane.clone()?,
        title: agent.title.clone().unwrap_or_else(|| tab.label.clone()),
        preview: agent.preview.clone(),
        mark: Mark::None,
        state: match agent.status {
            AgentStatus::Blocked => State::NeedsYou,
            AgentStatus::Working => State::Working,
            AgentStatus::Done | AgentStatus::Idle | AgentStatus::Unknown => State::Idle,
        },
        status: agent.status,
        failure: None,
        running: 0,
        turn_started_ms: None,
        answered_ms: agent.changed_ms,
        terminal: true,
        place: place(workspace),
        pull_request: pull_request(workspace),
        unopened: workspace.unopened_commits.is_some(),
        labels: labels(workspace, &agent.labels),
    })
}

/// The agent's own labels, then its checkout's, each once whatever its case.
fn labels(workspace: &Workspace, agent: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    agent
        .iter()
        .chain(&workspace.labels)
        .filter(|label| seen.insert(label.to_lowercase()))
        .cloned()
        .collect()
}

fn pull_request(workspace: &Workspace) -> Option<RowPullRequest> {
    workspace.pull_request.as_ref().map(|pr| RowPullRequest {
        number: pr.number,
        tone: pr.tone,
    })
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

/// The agent's name with its first letter raised, as phones write it.
fn agent_name(chat: &Chat) -> Option<String> {
    let name = filled(chat.agent.as_deref())?;
    let mut letters = name.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

/// A chat nobody has written to yet.
fn awaits_first_prompt(chat: &Chat, summary: &ChatSummary) -> bool {
    summary.question.is_none()
        && filled(Some(&chat.title)).is_none()
        && filled(summary.first_prompt.as_deref()).is_none()
        && filled(summary.last_text.as_deref()).is_none()
        && summary.turn_started_ms.is_none()
        && summary.last_turn_ended_ms.is_none()
}

/// The chat's title, else its first prompt, else its agent's name.
fn title(chat: &Chat) -> String {
    let summary = chat.summary.as_ref();
    let prompt = summary.and_then(|summary| summary.first_prompt.as_deref());
    if let Some(title) = filled(Some(&chat.title)).or_else(|| filled(prompt)) {
        return title.to_owned();
    }
    let new = summary.is_some_and(|summary| awaits_first_prompt(chat, summary));
    match (agent_name(chat), new) {
        (Some(agent), true) => format!("New {agent} chat"),
        (None, true) => "New chat".into(),
        (Some(agent), false) => agent,
        (None, false) => "Chat".into(),
    }
}

/// A waiting question, else the summary the person asked for while it still
/// holds, else the latest answer.
fn preview(chat: &Chat) -> (Mark, Option<String>) {
    let Some(summary) = &chat.summary else {
        return (Mark::None, None);
    };
    let holds = |at_ms: &u64| {
        summary
            .last_turn_ended_ms
            .is_none_or(|ended| ended <= *at_ms)
    };
    if summary.question.is_none() {
        match &summary.row_summary {
            Some(RowSummary::Pending { .. }) => {
                return (Mark::Summary, Some("Summarizing…".into()));
            }
            Some(RowSummary::Ready { text, at_ms }) if holds(at_ms) => {
                return (Mark::Summary, Some(text.clone()));
            }
            Some(RowSummary::Failed { reason, at_ms }) if holds(at_ms) => {
                return (Mark::NoSummary, Some(format!("No summary: {reason}")));
            }
            _ => {}
        }
        if awaits_first_prompt(chat, summary) {
            return (Mark::None, Some("Waiting for your first prompt".into()));
        }
    }
    (
        Mark::None,
        said(summary.question.as_ref(), summary.last_text.as_deref()),
    )
}

/// Where `chat` stands: as its transcript says, else, before one arrived, as
/// its pane does, whose status is older but real.
fn state(chat: &Chat) -> State {
    let Some(summary) = &chat.summary else {
        return pane_state(chat.status);
    };
    if summary.question.is_some() {
        return State::Asking;
    }
    match summary.standing {
        Some(Standing::Starting) if !summary.connected => pane_state(chat.status),
        Some(standing) => State::of(standing),
        None => pane_state(chat.status),
    }
}

fn pane_state(status: AgentStatus) -> State {
    match status {
        AgentStatus::Blocked => State::NeedsYou,
        AgentStatus::Working => State::Working,
        AgentStatus::Idle | AgentStatus::Done => State::Idle,
        AgentStatus::Unknown => State::Starting,
    }
}

#[cfg(test)]
mod tests {
    use super::generated;

    #[test]
    fn only_a_made_up_name_is_left_out() {
        for name in ["calm-star-85bf", "worktree-misty-meadow-227a"] {
            assert!(generated(name), "{name}");
        }
        for name in [
            "main",
            "v2 moonframe",
            "fix-the-rail",
            "calm-star-85bg",
            "a-b-c-85bf",
            "",
        ] {
            assert!(!generated(name), "{name}");
        }
    }
}
