//! An agent as the Mobile Agent View draws it: what its device's daemon
//! tells the phones (`crate::agent_rows`), brought up to date by the chat
//! this window is attached to, with the read mark and the clock laid over.
//! The Luau component `sheprd-stream-row` puts it into words.

use super::hex;
use crate::{
    agent_rows::{AgentRowSets, Reached, Sets},
    chat::RowPreview,
    config::Theme,
    device_tags::Daemon,
    endpoint::Endpoint,
    pull_request::tone_color,
    sidebar::agents::listed::Listed,
    window::SheprdWindow,
};
use chrono::{DateTime, Local};
use gpui::App;
use serde_json::{Value, json};
use sheprd_chat_protocol::Transcript;
use sheprd_client::protocol::AgentStatus;
use sheprd_remote_control::control::agent_rows::{
    AgentRow, Mark, State,
    text::{Plain, plain},
};
use std::{collections::BTreeMap, sync::Arc};

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;
const DAY_MS: u64 = 24 * HOUR_MS;

fn now_ms() -> u64 {
    u64::try_from(Local::now().timestamp_millis()).unwrap_or(0)
}

impl SheprdWindow {
    /// Which daemons' rows are drawn, and at which minute. Like the
    /// sidebar's own words their times move by the minute: a second hand
    /// would build every row each second.
    pub(super) fn agent_rows_stamp(&self, cx: &App) -> (u64, u64) {
        if self.config.features.moonframe_layouts {
            (AgentRowSets::revision(cx), now_ms() / MINUTE_MS)
        } else {
            Default::default()
        }
    }

    /// What draws each agent's row, while a layout can show them.
    pub(super) fn agent_rows(&self, cx: &App) -> Option<Rows<'_>> {
        self.config.features.moonframe_layouts.then(|| Rows {
            now_ms: now_ms(),
            sets: AgentRowSets::current(cx),
            theme: &self.theme,
        })
    }

    /// The `reachable` devices, each with what tells that an agent there
    /// changed state.
    pub(in crate::sidebar) fn reached_agent_rows(
        &self,
        reachable: &BTreeMap<String, Daemon>,
    ) -> BTreeMap<String, Reached> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut reached: BTreeMap<String, Reached> = reachable
            .iter()
            .map(|(id, daemon)| {
                let daemon = daemon.clone();
                (id.clone(), Reached { daemon, states: 0 })
            })
            .collect();
        for (index, agent) in self.panel_agents() {
            let device = self.endpoints.get(index);
            if let Some(device) = device.and_then(|device| reached.get_mut(&device.id)) {
                let mut hasher = DefaultHasher::new();
                agent.id().hash(&mut hasher);
                super::status_name(self.listed_status(index, &agent)).hash(&mut hasher);
                // Summed, so that their order does not count.
                device.states = device.states.wrapping_add(hasher.finish());
            }
        }
        reached
    }
}

/// An agent as the window knows it.
pub(super) struct Known<'a> {
    pub(super) agent: &'a Listed<'a>,
    /// Its chat, when the window is attached to it and up to date.
    pub(super) attached: Option<&'a Transcript>,
    pub(super) endpoint: &'a Endpoint,
    pub(super) preview: Option<&'a RowPreview>,
    pub(super) status: AgentStatus,
    pub(super) title: Option<&'a str>,
    pub(super) unread: bool,
}

pub(super) struct Rows<'a> {
    now_ms: u64,
    sets: Arc<Sets>,
    theme: &'a Theme,
}

impl Rows<'_> {
    pub(super) fn row(&self, known: Known<'_>) -> Value {
        let device = &known.endpoint.id;
        let mut row = known
            .agent
            .favorite_key()
            .and_then(|key| self.sets.row(device, &key))
            .cloned()
            .map_or_else(
                || known.row(),
                |row| with_screen(at(row, known.status), known.preview),
            );
        if let Some(transcript) = known.attached {
            row.follow(transcript);
        }
        let computer = self.sets.computer(device);
        state(
            row,
            computer.unwrap_or(&known.endpoint.label),
            known.unread,
            self.theme,
            self.now_ms,
        )
    }
}

/// `row` with what the window read of its terminal's screen, when its daemon
/// sent none: the daemon reads screens only while a phone is connected.
fn with_screen(mut row: AgentRow, screen: Option<&RowPreview>) -> AgentRow {
    if row.terminal && row.preview.is_none() {
        row.preview = screen.and_then(|screen| screen.text.clone());
    }
    row
}

/// `row` once its pane's status is `status`: the window hears of a change
/// before the daemon's next answer tells it.
fn at(mut row: AgentRow, status: AgentStatus) -> AgentRow {
    if row.status == status {
        return row;
    }
    row.status = status;
    row.state = match status {
        AgentStatus::Blocked if row.state == State::Asking => State::Asking,
        AgentStatus::Blocked => State::NeedsYou,
        AgentStatus::Working if row.state == State::Working => State::Working,
        AgentStatus::Working => {
            // When this turn began, only its daemon can say.
            row.turn_started_ms = None;
            State::Working
        }
        AgentStatus::Done | AgentStatus::Idle | AgentStatus::Unknown => match row.state {
            State::Asking | State::NeedsYou | State::Working => State::Idle,
            state => state,
        },
    };
    row
}

impl Known<'_> {
    /// Its row by what the window knows alone, when its daemon sent none: an
    /// older build's, or none running.
    fn row(&self) -> AgentRow {
        let chat = match self.agent {
            Listed::Herdr1 { agent, .. } => crate::chat::holds_chat(&agent.tokens),
            Listed::Core(core) => core
                .info
                .is_some_and(|info| sheprd_core_client::convert::chat_endpoint(info).is_some()),
        };
        // A chat's screen is its composer, not what it said.
        let said = self.preview.filter(|_| !chat);
        AgentRow {
            pane: self.agent.id().to_owned(),
            title: self.title.unwrap_or(self.agent.name()).to_owned(),
            preview: said.and_then(|preview| preview.text.clone()),
            mark: Mark::None,
            place: self.agent.place().map(|(place, _)| place.to_owned()),
            terminal: !chat,
            state: match self.status {
                AgentStatus::Blocked => State::NeedsYou,
                AgentStatus::Working => State::Working,
                AgentStatus::Done | AgentStatus::Idle | AgentStatus::Unknown => State::Idle,
            },
            status: self.status,
            failure: None,
            running: 0,
            turn_started_ms: said.and_then(|preview| preview.turn_started_ms),
            answered_ms: said.and_then(|preview| preview.last_turn_ended_ms),
            pull_request: None,
            unopened: false,
            labels: Vec::new(),
        }
    }
}

/// `row` as the view reads it, at `now_ms`.
pub(super) fn state(
    row: AgentRow,
    computer: &str,
    unread: bool,
    theme: &Theme,
    now_ms: u64,
) -> Value {
    let words = |text: &str| {
        if row.terminal {
            Plain {
                text: text.to_owned(),
                code: Vec::new(),
            }
        } else {
            plain(text)
        }
    };
    let title = words(&row.title);
    let preview = row.preview.as_deref().map(words);
    let finished = unread || row.status == AgentStatus::Done;
    let clock = match row.state {
        State::Working => row
            .turn_started_ms
            .map(|ms| elapsed(now_ms.saturating_sub(ms))),
        State::Idle if row.running == 0 => row.answered_ms.map(|ms| ago(now_ms.saturating_sub(ms))),
        _ => None,
    };
    // One place says the time: the status line when it has it, else the
    // end of the title's line.
    let time = row
        .answered_ms
        .filter(|_| row.terminal || clock.is_none())
        .and_then(|ms| label(ms, now_ms));
    json!({
        "clock": clock.filter(|_| !row.terminal),
        "code": preview.as_ref().map(|preview| &preview.code),
        "computer": computer,
        "date": row.turn_started_ms.max(row.answered_ms),
        "failure": row.failure,
        "labels": row.labels,
        "finished": finished,
        "place": row.place,
        "pr": row.pull_request.map(|pr| json!({
            "color": hex(tone_color(pr.tone, theme)),
            "number": pr.number,
            "tone": pr.tone,
        })),
        "preview": preview.map(|preview| preview.text),
        "running": row.running,
        "state": row.state,
        "status": status(&row),
        "summary": row.mark,
        "terminal": row.terminal,
        "time": time,
        "title": title.text,
        "title_code": title.code,
        "unopened": row.unopened,
    })
}

/// The status its row is ordered and marked by, as phones order theirs.
fn status(row: &AgentRow) -> &'static str {
    match row.status {
        _ if row.state == State::Asking => "blocked",
        AgentStatus::Blocked => "blocked",
        AgentStatus::Working => "working",
        _ if row.state == State::Working || row.running > 0 => "working",
        AgentStatus::Done => "done",
        AgentStatus::Idle | AgentStatus::Unknown => "idle",
    }
}

/// How long a turn has run: "<1m", "4m", "1h 2m".
fn elapsed(ms: u64) -> String {
    match ms {
        0..MINUTE_MS => "<1m".into(),
        MINUTE_MS..HOUR_MS => format!("{}m", ms / MINUTE_MS),
        _ => format!("{}h {}m", ms / HOUR_MS, ms % HOUR_MS / MINUTE_MS),
    }
}

/// How long ago it answered: "just now", "3m ago", "2h ago", "5d ago".
fn ago(ms: u64) -> String {
    match ms {
        0..MINUTE_MS => crate::ago::text(0),
        MINUTE_MS..HOUR_MS => format!("{}m ago", ms / MINUTE_MS),
        HOUR_MS..DAY_MS => format!("{}h ago", ms / HOUR_MS),
        _ => format!("{}d ago", ms / DAY_MS),
    }
}

/// When it answered, at the end of the title's line: "now", "3m", "2h", the
/// weekday, then the date.
fn label(at_ms: u64, now_ms: u64) -> Option<String> {
    let ms = now_ms.saturating_sub(at_ms);
    if ms >= DAY_MS {
        let at = DateTime::from_timestamp_millis(i64::try_from(at_ms).ok()?)?.with_timezone(&Local);
        let format = if ms < 6 * DAY_MS { "%a" } else { "%b %-d" };
        return Some(at.format(format).to_string());
    }
    Some(match ms {
        0..MINUTE_MS => "now".into(),
        MINUTE_MS..HOUR_MS => format!("{}m", ms / MINUTE_MS),
        _ => format!("{}h", ms / HOUR_MS),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
