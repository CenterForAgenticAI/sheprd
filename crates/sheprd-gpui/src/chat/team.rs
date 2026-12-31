//! The chats a chat started, as its strip and Board show them: where each
//! one stands, what its checks prove, and what it asks of the person.
// i18n: migrated

use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

use gpui::App;
use sheprd_chat_protocol::{
    EntryKind, PermissionId, PlanStatus, PullRequest, PullRequestAction, Status, ToolStatus,
    Transcript,
    proof::{Proof, Verdict},
};
use sheprd_client::protocol::AgentStatus;

use super::{Surface, chats::ChatPane};
use crate::{
    SheprdWindow,
    agent_answers::Request,
    core_terminals::Host,
    i18n::fl,
    motion::Toggle,
    notifications::safe_text,
    pull_request::Tone,
    space_origin::{OriginKind, OriginTarget, SpaceOrigin},
};

/// How long a request that just came up takes no answer: a press already on
/// its way was meant for what showed there before.
const ARRIVING: Duration = Duration::from_millis(600);
/// Characters kept of what an agent says it does.
const DOING: usize = 200;

/// Where a started chat stands, most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Standing {
    /// It waits on an answer.
    Asks,
    /// Its agent stopped working.
    Failed,
    /// Its checks passed after its last edit.
    Ready,
    /// It stopped with code no passing check covers.
    NotReady,
    Working,
    /// It stopped, with no code to check.
    Done,
    Merged,
}

impl Standing {
    /// Where it stands whatever its checks say, or `None` when they decide.
    fn unchecked(transcript: &Transcript, merged: bool) -> Option<Self> {
        // The sidebar says so too, whether the agent then rests or quits.
        if transcript.standing() == sheprd_chat_protocol::Standing::SignIn {
            return Some(Self::Asks);
        }
        match transcript.status {
            Status::Failed { .. }
            | Status::Exited {
                restarts: false, ..
            } if !merged => return Some(Self::Failed),
            _ if !transcript.permissions.is_empty() => return Some(Self::Asks),
            Status::Working | Status::Starting => return Some(Self::Working),
            _ => {}
        }
        merged.then_some(Self::Merged)
    }

    /// [`Self::unchecked`] for a chat this window has no connection to: its
    /// `transcript` stopped at some point, and the daemon still says `status`.
    fn reported(status: AgentStatus, transcript: &Transcript, merged: bool) -> Option<Self> {
        let known = Self::unchecked(transcript, merged);
        let failed = matches!(transcript.status, Status::Failed { .. });
        match status {
            AgentStatus::Working => Some(Self::Working),
            // The daemon calls a failed chat blocked as well.
            AgentStatus::Blocked => known
                .filter(|known| *known == Self::Failed && failed)
                .or(Some(Self::Asks)),
            AgentStatus::Done => merged.then_some(Self::Merged),
            AgentStatus::Idle => match known {
                Some(Self::Asks | Self::Working) => merged.then_some(Self::Merged),
                // A failed chat reports blocked, so idle means it recovered;
                // an exited one still reports idle.
                Some(Self::Failed) if failed => merged.then_some(Self::Merged),
                known => known,
            },
            AgentStatus::Unknown => known,
        }
    }

    /// Whether nothing is left to do: the Board folds these away.
    pub(crate) fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Merged)
    }

    fn checked(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Proven => Self::Ready,
            Verdict::NoEdits => Self::Done,
            Verdict::Failed | Verdict::Stale | Verdict::Unproven => Self::NotReady,
        }
    }

    pub(crate) fn word(self) -> String {
        match self {
            Self::Asks => fl!("chat-board-asks"),
            Self::Failed => fl!("chat-board-failed"),
            Self::Ready => fl!("chat-board-ready"),
            Self::NotReady => fl!("chat-board-not-ready"),
            Self::Working => fl!("chat-board-working"),
            Self::Done => fl!("chat-board-done"),
            Self::Merged => fl!("chat-board-merged"),
        }
    }
}

/// One chat another started.
pub(crate) struct Member<'a> {
    pub(crate) chat: &'a ChatPane,
    /// What it runs now, while it works.
    pub(crate) doing: Option<String>,
    /// Whether `standing` is current, from its own connection or else the
    /// daemon, rather than where it stood when both were lost.
    pub(crate) known: bool,
    /// Whether its transcript is up to date, so the times in it count.
    pub(crate) live: bool,
    /// Whether `pull` is its own checkout's, the only one its checks speak
    /// for, rather than the last one it worked on.
    pub(crate) own_pull: bool,
    /// What its checks prove, once it stopped.
    pub(crate) proof: Proof,
    pub(crate) pull: Option<PullRequest>,
    pub(crate) request: Option<Request>,
    /// How much it left running past its turn, unless it failed or asks.
    pub(crate) running: usize,
    pub(crate) standing: Standing,
    pub(crate) title: String,
}

impl Member<'_> {
    /// Where a press on the chat goes.
    pub(crate) fn origin(&self) -> SpaceOrigin {
        SpaceOrigin {
            kind: OriginKind::Chat,
            identifier: self.title.clone(),
            title: None,
            target: OriginTarget::Chat(Box::new(self.chat.target.clone())),
        }
    }
}

/// What a chat keeps for the team it is in or leads.
#[derive(Debug, Default)]
pub(crate) struct Ui {
    /// The strip's rows, over the composer of the chat that started them.
    pub(crate) strip: Toggle,
    /// The Board's chats whose work is over, folded away at first.
    pub(crate) over: Toggle,
    /// The request last shown for this chat, and since when.
    asked: Cell<Option<(uuid::Uuid, PermissionId, Instant)>>,
    /// What the transcript proved at that change.
    proof: RefCell<Option<((u64, u64), Proof)>>,
}

impl Ui {
    /// Notes that `request` shows, to refuse presses meant for another.
    pub(crate) fn note(&self, request: &Request, now: Instant) {
        let same = self
            .asked
            .get()
            .is_some_and(|(epoch, id, _)| (epoch, id) == (request.epoch, request.permission));
        if !same {
            self.asked
                .set(Some((request.epoch, request.permission, now)));
        }
    }

    /// As if the request had shown for a while.
    #[cfg(test)]
    pub(crate) fn settle(&self) {
        if let Some((epoch, id, since)) = self.asked.get()
            && let Some(since) = since.checked_sub(ARRIVING)
        {
            self.asked.set(Some((epoch, id, since)));
        }
    }

    /// Whether `request` has shown long enough to be what a press answers.
    pub(crate) fn settled(&self, request: &Request, now: Instant) -> bool {
        self.asked.get().is_some_and(|(epoch, id, since)| {
            (epoch, id) == (request.epoch, request.permission)
                && now.saturating_duration_since(since) >= ARRIVING
        })
    }
}

impl ChatPane {
    /// What this chat's checks prove, read again only when it changed.
    pub(crate) fn proof(&self) -> Proof {
        let changes = self.session.changes();
        let mut kept = self.team.proof.borrow_mut();
        if let Some((at, proof)) = kept.as_ref()
            && *at == changes
        {
            return proof.clone();
        }
        let proof = Proof::of(self.session.transcript());
        *kept = Some((changes, proof.clone()));
        proof
    }
}

/// The newest pull request the chat opened or pushed to.
pub(crate) fn worked_on(transcript: &Transcript) -> Option<&PullRequest> {
    transcript.pull_requests.iter().rev().find(|pull| {
        pull.actions.iter().any(|action| {
            matches!(
                action,
                PullRequestAction::Created | PullRequestAction::Pushed
            )
        })
    })
}

/// The call the agent runs, else the step of its plan it is at.
fn doing(transcript: &Transcript) -> Option<String> {
    let running = transcript
        .entries
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry.kind, EntryKind::User { .. }))
        .find_map(|entry| match &entry.kind {
            EntryKind::Tool(tool) if tool.status == ToolStatus::InProgress => {
                Some(tool.title.trim_matches('`'))
            }
            _ => None,
        });
    let step = || {
        transcript
            .plan
            .iter()
            .find(|step| step.status == PlanStatus::InProgress)
            .map(|step| step.content.as_str())
    };
    let text = safe_text(running.or_else(step)?, DOING);
    (!text.trim().is_empty()).then_some(text)
}

/// The first thing the agent left running past its turn.
fn left_running(transcript: &Transcript) -> Option<String> {
    let activity = transcript
        .activities
        .iter()
        .find(|activity| activity.is_running())?;
    let text = safe_text(&activity.label, DOING);
    (!text.trim().is_empty()).then_some(text)
}

impl SheprdWindow {
    /// The chats `chat` started, most urgent first and merged ones last.
    pub(in crate::chat) fn chat_team(&self, chat: &ChatPane, cx: &App) -> Vec<Member<'_>> {
        let mut team: Vec<_> = self
            .chats
            .children_of(chat)
            .into_iter()
            .map(|child| self.chat_member(child, cx))
            .collect();
        team.sort_by_key(|member| member.standing);
        team
    }

    pub(in crate::chat) fn chat_member<'a>(&self, chat: &'a ChatPane, cx: &App) -> Member<'a> {
        let transcript = chat.session.transcript();
        let own = self.chat_own_pull_request(chat);
        let own_pull = own.is_some();
        let pull = own.or_else(|| worked_on(transcript).cloned());
        let merged = pull
            .as_ref()
            .is_some_and(|pull| self.chat_pull_merged(chat, pull));
        let live = chat.attached();
        let reported = (!live)
            .then(|| self.chat_reported_status(chat))
            .flatten()
            .filter(|status| *status != AgentStatus::Unknown);
        let unchecked = match reported {
            Some(status) => Standing::reported(status, transcript, merged),
            None => Standing::unchecked(transcript, merged),
        };
        // Reading the checks of a long chat takes longer than a frame, and one
        // that works changes with every word: they are read once they count.
        let proof = match unchecked {
            None | Some(Standing::Failed) => chat.proof(),
            Some(_) => Proof::default(),
        };
        let mut standing = unchecked.unwrap_or_else(|| Standing::checked(proof.verdict()));
        let mut running = 0;
        let rests = matches!(standing, Standing::Ready | Standing::NotReady);
        if live && (rests || standing.is_over()) {
            running = transcript.still_running();
            // One to merge or send back stays with its buttons: that work
            // may be a server that never ends.
            if running > 0 && standing.is_over() {
                standing = Standing::Working;
            }
        }
        let doing = match standing {
            Standing::Working if running > 0 => left_running(transcript),
            Standing::Working if live => doing(transcript),
            _ => None,
        };
        Member {
            chat,
            doing,
            known: live || reported.is_some(),
            live,
            own_pull,
            proof,
            pull,
            request: (live && standing == Standing::Asks)
                .then(|| Request::of(chat))
                .flatten(),
            running,
            standing,
            title: task(transcript)
                .or_else(|| self.creator_title(chat, cx))
                .unwrap_or_else(|| safe_text(chat.session.agent(), 24)),
        }
    }

    /// What the daemon says of the agent `chat` belongs to, if it lists one.
    fn chat_reported_status(&self, chat: &ChatPane) -> Option<AgentStatus> {
        let core = |host: &Host, terminal| {
            self.core_terminals
                .reported(host, terminal)
                .map(|info| info.agent)
        };
        match &chat.target.surface {
            Surface::Herdr => self
                .live
                .snapshot
                .as_deref()?
                .agents
                .iter()
                .find(|agent| agent.pane_id == chat.target.pane_id)
                .map(|agent| agent.agent_status),
            Surface::Core(terminal) => core(&Host::Local, terminal),
            Surface::RemoteCore { host, terminal } => core(host, terminal),
        }
    }

    /// Whether `pull` is merged, as GitHub said or as `chat` did it.
    pub(crate) fn chat_pull_merged(&self, chat: &ChatPane, pull: &PullRequest) -> bool {
        if let Some(known) = self.rail_pull_request(&pull.url) {
            return known.tone() == Tone::Merged;
        }
        chat.session
            .transcript()
            .pull_requests
            .iter()
            .any(|seen| seen.is(pull) && seen.actions.contains(&PullRequestAction::Merged))
    }
}

/// What the chat was started to do, which names it here for good: its tab
/// takes the name of each later prompt, such as the one that sends it back.
fn task(transcript: &Transcript) -> Option<String> {
    if let Some(delegation) = &transcript.delegation {
        return Some(safe_text(&delegation.label, 80));
    }
    let mut prompts = transcript
        .entries
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::User { .. }));
    let first = prompts.next()?;
    // Another prompt than its brief is the person's, and may be anything.
    transcript.brief(first.id)?;
    let EntryKind::User { text, .. } = &first.kind else {
        return None;
    };
    Some(safe_text(&sheprd_chat_protocol::brief::label(text), 80))
}

/// How many of `team` are in each standing worth counting, in words.
pub(crate) fn counts(team: &[Member<'_>]) -> Vec<(Standing, String)> {
    let count = |standing| {
        team.iter()
            .filter(|member| member.standing == standing)
            .count()
    };
    let mut said = Vec::new();
    for standing in [
        Standing::Asks,
        Standing::Failed,
        Standing::Ready,
        Standing::NotReady,
        Standing::Working,
        Standing::Merged,
    ] {
        let count = count(standing);
        if count == 0 {
            continue;
        }
        let words = match standing {
            Standing::Asks => fl!("chat-board-count-asks", count = count),
            Standing::Failed => fl!("chat-board-count-failed", count = count),
            Standing::Ready => fl!("chat-board-count-ready", count = count),
            Standing::NotReady => fl!("chat-board-count-not-ready", count = count),
            Standing::Working => fl!("chat-board-count-working", count = count),
            Standing::Merged => fl!("chat-board-count-merged", count = count),
            Standing::Done => continue,
        };
        said.push((standing, words));
    }
    said
}

#[cfg(test)]
mod tests;
