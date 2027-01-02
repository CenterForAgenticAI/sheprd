//! What an agent is doing, read from its chat rather than from the daemon's
//! copy whenever this window is attached to that chat: `sheprd-acp` knows
//! when a prompt goes out, when its turn ends, and what it asks, so rows,
//! tabs, workspaces, and the Overview show that at once and agree. An agent
//! with no chat here, or one only observed, keeps the daemon's status.
//!
//! What an ended turn left running, such as a background shell, reads as
//! working, each place by what else it can show: see [`Reading`]. Only looks
//! change here. `sheprd-acp` still reports the turn alone, which releases its
//! locks, ends waits on the agent, and lets "finished" notifications fire
//! once.

use super::{ChatMark, listed::Listed};
use crate::{
    SheprdWindow,
    chat::{ChatInput, chats::ChatPane, drafts::Place},
    core_terminals::Host,
    i18n::fl,
    roles::Badge,
    session_model::Sessions,
};
use sheprd_backend::{TerminalId, TerminalInfo};
use sheprd_chat_protocol::{Role, Standing, Transcript};
use sheprd_client::protocol::{AgentStatus, ClientShellAgent, ClientShellSnapshot, ClientShellTab};
use sheprd_session::{Keeper, session::most_pressing};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// One agent's status, and what its chat still runs past the turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Reading {
    /// How many of `running` are monitors.
    monitors: usize,
    /// Everything the agent started that still runs.
    running: usize,
    /// The turn's status, whatever runs on after it.
    turn: AgentStatus,
    /// What its chat says of itself, while this window is attached to one
    /// that says.
    said: Option<Said>,
}

/// What a chat says that a status has no word for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Said {
    /// When its latest turn ended, in Unix milliseconds.
    ended_ms: Option<u64>,
    /// It asks a question, rather than for leave to run a tool.
    question: bool,
    standing: Standing,
    /// When the turn running now began.
    started_ms: Option<u64>,
}

impl Said {
    fn of(transcript: &Transcript) -> Self {
        let standing = transcript.standing();
        Self {
            // A running turn says its own time, and may be long.
            ended_ms: (!standing.in_turn())
                .then(|| transcript.last_turn_ended_ms())
                .flatten(),
            question: transcript
                .permissions
                .first()
                .is_some_and(|asked| asked.question.is_some()),
            standing,
            started_ms: transcript.turn.map(|turn| turn.started_ms),
        }
    }
}

/// The word at the end of an agent's row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Word {
    /// It only informs, and is drawn muted.
    pub(crate) quiet: bool,
    pub(crate) text: String,
    /// It is a time, which names no state to a screen reader.
    pub(crate) time: bool,
}

/// How long a turn has run, by the minute: the sidebar is cached, and a
/// second hand would rebuild it every second.
pub(crate) fn running_for(ms: u64) -> String {
    match ms / 60_000 {
        0 => fl!("sidebar-word-under-minute"),
        minutes @ 1..60 => fl!("sidebar-word-minutes", count = minutes),
        minutes => fl!(
            "sidebar-word-hours",
            hours = minutes / 60,
            minutes = minutes % 60
        ),
    }
}

/// How long ago a chat answered, as short as the phones say it: the names
/// beside it need the room.
pub(crate) fn age(ms: u64) -> String {
    match ms / 60_000 {
        0 => fl!("sidebar-word-now"),
        minutes @ 1..60 => fl!("sidebar-word-minutes", count = minutes),
        minutes @ 60..1440 => fl!("sidebar-word-age-hours", count = minutes / 60),
        minutes => fl!("sidebar-word-age-days", count = minutes / 1440),
    }
}

impl Reading {
    fn reported(status: AgentStatus) -> Self {
        Self {
            monitors: 0,
            running: 0,
            said: None,
            turn: status,
        }
    }

    /// The agent's chat, while attached, else `reported`. `rest` is what the
    /// daemon will call the agent once it hears that its turn ended.
    fn of(chat: Option<&ChatPane>, reported: AgentStatus, rest: AgentStatus) -> Self {
        let Some(chat) = chat.filter(|chat| chat.attached()) else {
            return Self::reported(reported);
        };
        let transcript = chat.session.transcript();
        // An observed agent's log does not say when it waits or ends.
        let said = match chat.input() {
            ChatInput::Composer => Some(Said::of(transcript)),
            ChatInput::ReadOnly | ChatInput::Terminal => None,
        };
        Self {
            monitors: crate::sidebar::monitors::running(transcript),
            running: transcript.still_running(),
            said,
            turn: said.map_or(reported, |said| turn_status(reported, said.standing, rest)),
        }
    }

    /// The mark to draw for `shown`, one of this reading's statuses, when
    /// the status's own would say less.
    fn mark_for(self, shown: AgentStatus) -> Option<ChatMark> {
        match self.said.map(|said| said.standing) {
            Some(Standing::Failed) => Some(ChatMark::Failed),
            Some(Standing::Starting)
                if matches!(shown, AgentStatus::Idle | AgentStatus::Unknown) =>
            {
                Some(ChatMark::Starting)
            }
            _ => (shown == AgentStatus::Working && self.turn != AgentStatus::Working)
                .then_some(ChatMark::Background),
        }
    }

    pub(crate) fn row_mark(self) -> Option<ChatMark> {
        self.mark_for(self.row())
    }

    /// What the agent's row says at its end, at `now_ms`: none without a
    /// chat here that says, or with nothing to add to the mark.
    pub(crate) fn word(self, now_ms: u64) -> Option<Word> {
        let said = self.said?;
        let word = |text: String| Word {
            quiet: false,
            text,
            time: false,
        };
        let quiet = |text: String| Word {
            quiet: true,
            ..word(text)
        };
        let time = |word: Word| Word { time: true, ..word };
        match said.standing {
            Standing::Asking if said.question => Some(word(fl!("sidebar-word-question"))),
            Standing::Asking => Some(word(fl!("sidebar-word-permission"))),
            Standing::SignIn => Some(word(fl!("sidebar-word-sign-in"))),
            Standing::Failed => Some(word(fl!("sidebar-word-failed"))),
            Standing::Starting => Some(quiet(fl!("sidebar-word-starting"))),
            Standing::Working => said
                .started_ms
                .map(|started| time(word(running_for(now_ms.saturating_sub(started))))),
            Standing::Idle | Standing::Exited if self.running > 0 => {
                Some(quiet(fl!("sidebar-word-running", count = self.running)))
            }
            Standing::Idle | Standing::Exited => said
                .ended_ms
                .map(|ended| time(quiet(age(now_ms.saturating_sub(ended))))),
        }
    }

    /// For the Overview, which sorts agents by what the person owes them: a
    /// shell left running does not make a finished turn unfinished.
    pub(crate) fn turn(self) -> AgentStatus {
        self.turn
    }

    /// For the agent's own row, whose unread dot says a turn finished.
    pub(crate) fn row(self) -> AgentStatus {
        self.turn.while_running(self.running)
    }

    /// For its tab, which has only its status to say a turn finished.
    fn tab(self) -> AgentStatus {
        self.unless_done(self.running)
    }

    /// For its workspace, as its tab, but a monitor alone leaves the slot to
    /// the pulse that says so (`sidebar::monitors`).
    fn workspace(self) -> AgentStatus {
        self.unless_done(self.running.saturating_sub(self.monitors))
    }

    fn unless_done(self, running: usize) -> AgentStatus {
        match self.turn {
            AgentStatus::Done => AgentStatus::Done,
            turn => turn.while_running(running),
        }
    }
}

/// The status of an agent whose chat stands at `standing`. The daemon alone
/// knows whether a finished turn was seen, so an agent at rest keeps its
/// `reported` idle or done, and shows `rest` until the daemon hears.
fn turn_status(reported: AgentStatus, standing: Standing, rest: AgentStatus) -> AgentStatus {
    match standing {
        standing if standing.needs_user() => AgentStatus::Blocked,
        Standing::Working => AgentStatus::Working,
        Standing::Idle | Standing::Exited => match reported {
            AgentStatus::Blocked | AgentStatus::Working => rest,
            AgentStatus::Unknown => AgentStatus::Idle,
            AgentStatus::Done | AgentStatus::Idle => reported,
        },
        _ => reported,
    }
}

/// What Herdr 1 calls an agent whose turn ended: done until seen. Herdr 2
/// has no such state of its own and says idle.
fn rest(herdr_1: bool, focused: bool) -> AgentStatus {
    if herdr_1 && !focused {
        AgentStatus::Done
    } else {
        AgentStatus::Idle
    }
}

/// The status of a tab or workspace holding `agents`, each given as the
/// daemon reported it and as it shows: the daemon's own, `reported`, unless
/// one of them shows something else. Work outranks a finished turn here, as
/// in every session, so one agent's unread mark never hides another at work.
fn rollup(
    reported: AgentStatus,
    agents: impl IntoIterator<Item = (AgentStatus, AgentStatus)>,
) -> AgentStatus {
    let mut changed = false;
    let top = most_pressing(
        agents
            .into_iter()
            .inspect(|(told, shown)| changed |= told != shown)
            .map(|(_, shown)| shown),
    );
    if changed { top } else { reported }
}

/// The status of a tab holding `agents`, each given as the daemon reported
/// it and as its chat reads, and the mark to draw for it.
fn tab_status(
    reported: AgentStatus,
    agents: impl Iterator<Item = (AgentStatus, Reading)> + Clone,
) -> (AgentStatus, Option<ChatMark>) {
    let status = rollup(
        reported,
        agents.clone().map(|(told, reading)| (told, reading.tab())),
    );
    let marks = agents.map(|(_, reading)| (reading.tab(), reading.mark_for(reading.tab())));
    (status, shared_mark(status, marks))
}

/// The mark of a tab or workspace showing `status`, from how each of its
/// agents shows there: an agent's own when every agent in that status draws
/// it, so a failed chat never hides a question, nor a shell left running an
/// agent at work.
fn shared_mark(
    status: AgentStatus,
    agents: impl IntoIterator<Item = (AgentStatus, Option<ChatMark>)>,
) -> Option<ChatMark> {
    let mut marks = agents
        .into_iter()
        .filter(|(shown, _)| *shown == status)
        .map(|(_, mark)| mark);
    let first = marks.next()??;
    marks.all(|mark| mark == Some(first)).then_some(first)
}

impl SheprdWindow {
    /// What `agent` is doing, of the host at `index`.
    pub(crate) fn listed_reading(&self, index: usize, agent: &Listed<'_>) -> Reading {
        Reading::of(
            self.listed_chat_pane(index, agent),
            agent.status(),
            rest(!agent.is_core(), agent.focused()),
        )
    }

    /// The status `agent`'s row shows, of the host at `index`.
    pub(crate) fn listed_status(&self, index: usize, agent: &Listed<'_>) -> AgentStatus {
        self.listed_reading(index, agent).row()
    }

    /// The chat pane of `agent`, while this window attaches to it.
    /// The window's Herdr 1 chats are those of its selected host, whose pane
    /// ids another host may repeat; a herdr-core chat's key names its host.
    pub(crate) fn listed_chat_pane(&self, index: usize, agent: &Listed<'_>) -> Option<&ChatPane> {
        self.chats.pane(&self.listed_chat_key(index, agent)?)
    }

    fn listed_chat_key(&self, index: usize, agent: &Listed<'_>) -> Option<String> {
        match self.listed_draft_place(index, agent)? {
            Place::Herdr { pane, .. } if index == self.selected_endpoint => Some(pane),
            Place::Herdr { .. } | Place::LocalMoltis { .. } => None,
            Place::Core { key } => Some(key),
        }
    }

    /// The role `agent` acts in, as its chat last said here. Unlike what it
    /// is doing, that holds while the chat rests unattached.
    pub(crate) fn listed_role(&self, index: usize, agent: &Listed<'_>) -> Option<&Role> {
        self.chats.role(&self.listed_chat_key(index, agent)?)
    }

    /// The badge of a Herdr 1 `tab`: the role of its focused agent, or of
    /// the first that has one.
    pub(crate) fn herdr_tab_role(
        &self,
        snapshot: &ClientShellSnapshot,
        tab: &ClientShellTab,
    ) -> Option<Badge> {
        let agents = || {
            let agents = snapshot.agents.iter();
            agents.filter(|agent| agent.tab_id == tab.tab_id)
        };
        let role = |agent: &ClientShellAgent| self.chats.role(&agent.pane_id);
        agents()
            .filter(|agent| agent.focused)
            .chain(agents())
            .find_map(role)
            .map(Badge::from)
    }

    /// The badge of a tab of `host`'s herdr-core: the role of the pane in
    /// use, or of the first that has one.
    pub(crate) fn core_tab_role(
        &self,
        host: &Host,
        active: Option<&TerminalId>,
        terminals: &[&TerminalId],
    ) -> Option<Badge> {
        active
            .into_iter()
            .chain(terminals.iter().copied())
            .find_map(|terminal| {
                let key = crate::chat::core_pane::key_on(host, terminal);
                self.chats.role(&key)
            })
            .map(Badge::from)
    }

    /// What a Herdr 1 agent of the host at `index` is doing.
    pub(crate) fn herdr_reading(&self, index: usize, agent: &ClientShellAgent) -> Reading {
        Reading::of(
            (index == self.selected_endpoint)
                .then(|| self.chats.pane(&agent.pane_id))
                .flatten(),
            agent.agent_status,
            rest(true, agent.focused),
        )
    }

    /// What the agent in a terminal of `host`'s herdr-core is doing.
    pub(crate) fn core_reading(&self, host: &Host, info: &TerminalInfo) -> Reading {
        Reading::of(
            self.chats
                .pane(&crate::chat::core_pane::key_on(host, &info.id)),
            info.agent,
            rest(false, false),
        )
    }

    /// The status a Herdr 1 tab of the selected host shows, and its mark.
    pub(crate) fn herdr_tab_status(
        &self,
        snapshot: &ClientShellSnapshot,
        tab: &ClientShellTab,
    ) -> (AgentStatus, Option<ChatMark>) {
        let agents = snapshot
            .agents
            .iter()
            .filter(|agent| agent.tab_id == tab.tab_id)
            .map(|agent| {
                let reading = self.herdr_reading(self.selected_endpoint, agent);
                (agent.agent_status, reading)
            });
        tab_status(tab.agent_status, agents)
    }

    /// The status a tab of `host`'s herdr-core shows, whose core reports
    /// `reported` for its `terminals` together, and its mark.
    pub(crate) fn core_tab_status(
        &self,
        host: &Host,
        reported: AgentStatus,
        terminals: &[&TerminalId],
    ) -> (AgentStatus, Option<ChatMark>) {
        let agents = terminals
            .iter()
            .filter_map(|terminal| self.core_terminals.reported(host, terminal))
            .map(|info| (info.agent, self.core_reading(host, info)));
        tab_status(reported, agents)
    }

    /// [`Self::sessions`] as the window shows them: for looks only, as what
    /// acts on an agent's status follows the daemon's. The same sessions
    /// when no chat says otherwise.
    pub(crate) fn shown_sessions(&self, index: usize) -> Sessions {
        let mut sessions = self.sessions(index);
        if self.chats.panes().next().is_none() {
            return sessions;
        }
        let Some(endpoint) = self.endpoints.get(index) else {
            return sessions;
        };
        let host = Host::of(&crate::browser::scope(endpoint));
        let slots = [
            (Keeper::Herdr1, &mut sessions.herdr_1),
            (Keeper::App, &mut sessions.core),
        ];
        let marks = &mut sessions.marks;
        for (keeper, slot) in slots {
            let Some(session) = slot else {
                continue;
            };
            let readings: Vec<Reading> = session
                .agents
                .iter()
                .map(|agent| {
                    let chat = match keeper {
                        Keeper::Herdr1 if index == self.selected_endpoint => {
                            self.chats.pane(&agent.pane)
                        }
                        Keeper::Herdr1 => None,
                        Keeper::App => TerminalId::new(agent.pane.as_str())
                            .ok()
                            .map(|terminal| crate::chat::core_pane::key_on(&host, &terminal))
                            .and_then(|key| self.chats.pane(&key)),
                    };
                    Reading::of(
                        chat,
                        agent.status,
                        rest(keeper == Keeper::Herdr1, agent.focused),
                    )
                })
                .collect();
            let as_told = session
                .agents
                .iter()
                .zip(&readings)
                .all(|(agent, reading)| *reading == Reading::reported(agent.status));
            if !as_told {
                show(Arc::make_mut(session), &readings, marks);
            }
        }
        sessions
    }

    /// What the attached chats say that a cached sidebar, tab strip, or
    /// hosted layout shows, as one number: one that stays the same needs no
    /// redraw. The times count by the unit their words do. Read on every
    /// poll, so it allocates nothing.
    pub(crate) fn chat_marks_stamp(&self) -> u64 {
        let now_ms = now_ms();
        let roles = self.chats.roles().map(|(pane, role)| {
            let mut hasher = DefaultHasher::new();
            (pane, Badge::from(role), &role.name).hash(&mut hasher);
            hasher.finish()
        });
        self.chats
            .panes()
            .filter(|chat| chat.attached())
            .map(|chat| {
                let transcript = chat.session.transcript();
                let said = Said::of(transcript);
                let minutes = |then: Option<u64>| then.map(|at| now_ms.saturating_sub(at) / 60_000);
                let mut hasher = DefaultHasher::new();
                (
                    &chat.target.pane_id,
                    (said.standing, said.question),
                    minutes(said.started_ms),
                    // After an hour the word counts hours, then days.
                    minutes(said.ended_ms).map(|minutes| match minutes {
                        0..60 => (0, minutes),
                        60..1440 => (1, minutes / 60),
                        _ => (2, minutes / 1440),
                    }),
                    transcript.still_running(),
                    crate::sidebar::monitors::running(transcript),
                )
                    .hash(&mut hasher);
                hasher.finish()
            })
            .chain(roles)
            // A sum, so the panes' order does not count.
            .fold(0, u64::wrapping_add)
    }
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Puts the `readings` of `session`'s agents, in their order, on the agents,
/// their tabs, and their workspaces, whose marks go to `marks` by id.
fn show(
    session: &mut sheprd_session::Session,
    readings: &[Reading],
    marks: &mut HashMap<String, ChatMark>,
) {
    let agents = &session.agents;
    for workspace in &mut session.workspaces {
        let inside = || {
            agents
                .iter()
                .zip(readings)
                .filter(|(agent, _)| agent.workspace == workspace.id)
        };
        let status = rollup(
            workspace.status,
            inside().map(|(agent, reading)| (agent.status, reading.workspace())),
        );
        for tab in &mut workspace.tabs {
            let agents = inside().filter(|(agent, _)| agent.tab == tab.id);
            tab.status = rollup(
                tab.status,
                agents.map(|(agent, reading)| (agent.status, reading.tab())),
            );
        }
        let mark = shared_mark(
            status,
            inside().map(|(_, reading)| {
                let shown = reading.workspace();
                (shown, reading.mark_for(shown))
            }),
        );
        if let Some(mark) = mark {
            marks.insert(workspace.id.clone(), mark);
        }
        workspace.status = status;
    }
    for (agent, reading) in session.agents.iter_mut().zip(readings) {
        agent.status = reading.row();
    }
}

#[cfg(test)]
mod tests;
