//! A chat's conversation across the agents that hold it.
//!
//! A chat may switch agents whenever its agent is idle. The conversation
//! stays in the transcript; the agent taking over gets a handoff
//! ([`sheprd_chat_protocol::handoff`]) with the user's next prompt. An agent
//! switched back to resumes its own session and hears only what happened
//! since it last took part.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    Agent, Entry, EntryId, EntryKind, Guest, TurnEnd,
    handoff::{self, Handoff, Limits, Scope},
    thread::{Withdrawals, file::Trimmed},
};

/// How the agent starting now takes over the conversation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Joining {
    /// It has never seen it: it gets the whole handoff.
    Fresh,
    /// It continues its own session, which saw everything up to `seen`.
    Resume { seen: EntryId },
}

/// Where an agent left the conversation: its session, and the last entry
/// it saw.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Left {
    seen: EntryId,
    session: String,
}

#[derive(Debug, Default)]
pub(super) struct Thread {
    /// Only an explicit Stop followed by a matching cancellation withdraws a request.
    stop_requested: Option<(i64, Option<EntryId>)>,
    /// The next ordinary prompt must tell the provider about the cancellation.
    pub(super) withdrawals: Withdrawals,
    /// A failed delivery must leave the withdrawal pending, just like a handoff.
    withdrawal_sent: bool,
    /// Lent to an agent for one prompt: what it hears of a stop, the chat's
    /// own agent has yet to hear.
    lent: bool,
    /// Several cancelled turns can precede the next ordinary prompt.
    first_unheard: Option<EntryId>,
    /// The incoming move whose quoted context still needs an acknowledgement.
    arrival: Option<uuid::Uuid>,
    /// The agent that held the conversation before the current one.
    before: Option<Agent>,
    /// The most the next handoff of the whole conversation takes, when not
    /// [`handoff::BUDGET`].
    budget: Option<Limits>,
    /// The same for one of what a returning agent missed.
    budget_since: Option<usize>,
    /// The conversation's first prompt, kept for handoffs once the
    /// transcript drops its oldest entries.
    first_prompt: Option<String>,
    /// The guest who wrote the first prompt, if the person did not.
    first_guest: Option<Guest>,
    /// The text sent ahead of the next prompt, for the agent that took over.
    handoff: Option<String>,
    /// The handoff the turn under way carried, until the agent answers: one
    /// it rejects goes with the next prompt again.
    in_flight: Option<String>,
    /// The agents that held the conversation, oldest first, each once.
    held: Vec<Agent>,
    /// How the agent starting now takes over; `None` for the chat's first.
    joining: Option<Joining>,
    /// One-use editor for an unsent rewind. A shared edit supersedes it.
    pub(super) launch_editor: Option<sheprd_chat_protocol::EditorId>,
    /// Where each agent switched away from left the conversation.
    left: HashMap<Agent, Left>,
    /// A resumed session replays its own history, which the transcript
    /// already shows: its updates are ignored until it opens.
    replaying: bool,
    /// Whether a loaded session brought conversation history (even if no user
    /// entry survived truncation).
    resumed_history: bool,
    /// What the current agent knows of the conversation while its handoff
    /// has not reached it yet; `None` once a turn carrying it was taken (or
    /// for the chat's first agent), when it has seen the whole transcript.
    undelivered: Option<Joining>,
}

/// The part a program taking the chat over needs ([`super::handover`]).
#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) struct Carried {
    #[serde(flatten)]
    withdrawals: Withdrawals,
    #[serde(default)]
    first_unheard: Option<EntryId>,
    before: Option<Agent>,
    first_prompt: Option<String>,
    first_guest: Option<Guest>,
    held: Vec<Agent>,
    left: Vec<(Agent, Left)>,
}

fn first_user_prompt(entries: &[Entry]) -> Option<(String, Option<Guest>)> {
    entries.iter().find_map(|entry| match &entry.kind {
        EntryKind::User { text, guest, .. } => Some((text.clone(), guest.clone())),
        _ => None,
    })
}

fn has_conversation(entries: &[Entry]) -> bool {
    entries
        .iter()
        .any(|entry| matches!(entry.kind, EntryKind::User { .. } | EntryKind::Agent { .. }))
}

impl Thread {
    pub(super) fn starting(
        config: &super::Config,
        transcript: &mut sheprd_chat_protocol::Transcript,
    ) -> Self {
        use sheprd_chat_protocol::continuation::{self, Fence};
        let Some(start) = &config.thread else {
            return Self::new(config.harness, &transcript.entries);
        };
        let (job, history, withdrawals) = match continuation::read(&start.dir, start.id) {
            Ok(None) => return Self::new(config.harness, &transcript.entries),
            Ok(Some(Fence::Receiving {
                job,
                history,
                withdrawals,
            })) => {
                transcript.read_only = true;
                (job, history, withdrawals)
            }
            Ok(Some(Fence::Arrived {
                job,
                history,
                withdrawals,
            })) => (job, history, withdrawals),
            _ => {
                transcript.read_only = true;
                return Self::new(config.harness, &transcript.entries);
            }
        };
        transcript.auto_accept = false;
        transcript.entries = history;
        let mut thread = Self::new(config.harness, &transcript.entries);
        if withdrawals.validate().is_ok()
            && let Some(context) = handoff::build_with(
                &transcript.entries,
                Scope::Full {
                    first_prompt: None,
                    first_guest: None,
                },
                &[],
                handoff::BUDGET,
                handoff::Reading {
                    withdrawals: Some(&withdrawals),
                    ..Default::default()
                },
            )
        {
            thread.withdrawals = withdrawals;
            thread.arrival = Some(job);
            thread.undelivered = Some(Joining::Fresh);
            thread.handoff = Some(context.text);
        } else {
            transcript.read_only = true;
        }
        thread
    }

    /// The thread of a chat started with `agent`, continuing the
    /// conversation `entries` already show, if any.
    pub(super) fn new(agent: Option<Agent>, entries: &[Entry]) -> Self {
        let mut thread = Self {
            held: agent.into_iter().collect(),
            ..Self::default()
        };
        thread.seed(entries);
        thread
    }

    /// Seeds the thread from history loaded into the transcript after
    /// construction, such as ACP `session/load` replay or checkpoint restore.
    pub(super) fn seed(&mut self, entries: &[Entry]) {
        if self.first_prompt.is_none()
            && let Some((text, guest)) = first_user_prompt(entries)
        {
            self.first_prompt = Some(text);
            self.first_guest = guest;
        }
        if has_conversation(entries) {
            self.resumed_history = true;
        }
    }

    pub(super) fn first_prompt(&self) -> Option<&str> {
        self.first_prompt.as_deref()
    }

    /// Whether the current agent knows the whole conversation, with no
    /// handoff still to reach it.
    pub(super) fn settled(&self) -> bool {
        self.arrival.is_none()
            && self.handoff.is_none()
            && self.in_flight.is_none()
            && self.joining.is_none()
            && self.undelivered.is_none()
            && !self.replaying
    }

    /// The last entry the agent's session knows, 0 for none, while it has
    /// yet to be told what followed. A move's quote is kept by its own fence.
    pub(super) fn unheard_after(&self) -> Option<EntryId> {
        if self.arrival.is_some() {
            return None;
        }
        self.undelivered.map(|joining| match joining {
            Joining::Fresh => EntryId(0),
            Joining::Resume { seen } => seen,
        })
    }

    /// The chat starts again with a session that an earlier run had yet to
    /// tell what followed `seen`: it is told once the session opens.
    pub(super) fn rejoin(&mut self, seen: EntryId) {
        let joining = match seen {
            EntryId(0) => Joining::Fresh,
            seen => Joining::Resume { seen },
        };
        self.joining = Some(joining);
        self.undelivered = Some(joining);
    }

    /// What a settled thread holds; `saved` gives the id an entry has in the
    /// kept thread, which stays when the shown ones change.
    pub(super) fn carried(&self, saved: impl Fn(EntryId) -> EntryId) -> Carried {
        Carried {
            withdrawals: self.withdrawals.clone(),
            first_unheard: self.first_unheard,
            before: self.before,
            first_prompt: self.first_prompt.clone(),
            first_guest: self.first_guest.clone(),
            held: self.held.clone(),
            left: self
                .left
                .iter()
                .map(|(agent, left)| {
                    let left = Left {
                        seen: saved(left.seen),
                        session: left.session.clone(),
                    };
                    (*agent, left)
                })
                .collect(),
        }
    }

    pub(super) fn carry(&mut self, carried: Carried) {
        self.withdrawals = carried.withdrawals;
        self.first_unheard = carried.first_unheard;
        self.before = carried.before;
        self.first_prompt = carried.first_prompt;
        self.first_guest = carried.first_guest;
        self.held = carried.held;
        self.left = carried.left.into_iter().collect();
    }

    /// Whether a prompt has reached an agent or a loaded session brought
    /// conversation history: only then is there a conversation to hand over.
    pub(super) fn started(&self) -> bool {
        self.first_prompt.is_some() || self.resumed_history
    }

    /// A prompt carrying `handoff` went to the agent.
    pub(super) fn prompted(
        &mut self,
        shown: &str,
        guest: Option<&Guest>,
        handoff: Option<String>,
        withdrawal_sent: bool,
    ) {
        self.withdrawal_sent = withdrawal_sent;
        self.in_flight = handoff;
        if self.first_prompt.is_none() {
            self.first_prompt = Some(shown.to_owned());
            self.first_guest = guest.cloned();
        }
    }

    /// `from`, whose session is `session`, leaves for `to` with the
    /// transcript ending at `seen`. Returns the session `to` should
    /// continue, if it took part before.
    pub(super) fn switch(
        &mut self,
        from: Option<(Agent, String)>,
        seen: Option<EntryId>,
        to: Agent,
    ) -> Option<String> {
        if self.waiting_for_first_prompt() {
            // An in-place restart must preserve the one-use fork quote.
            return None;
        }
        self.handoff = None;
        self.in_flight = None;
        if !self.started() {
            // Nothing to hand over: the new agent simply starts.
            self.joining = None;
            self.replaying = false;
            return None;
        }
        // An agent whose handoff never reached it saw only what it knew on
        // joining; one that joined fresh saw nothing, so it is handed the
        // whole conversation again rather than resumed.
        let seen = match self.undelivered.take() {
            None => seen,
            Some(Joining::Resume { seen }) => Some(seen),
            Some(Joining::Fresh) => None,
        };
        if let (Some((agent, session)), Some(seen)) = (from, seen)
            && sheprd_chat_protocol::restore::session_id_is_plain(&session)
        {
            // Provider commands such as /review advance the transcript
            // without delivering the withdrawal. Remember the gap now,
            // before another provider can acknowledge the instruction.
            let seen = match self.first_unheard.or_else(|| self.withdrawals.latest()) {
                Some(id) if self.withdrawals.pending => seen.min(EntryId(id.0.saturating_sub(1))),
                _ => seen,
            };
            self.left.insert(agent, Left { seen, session });
        }
        if !self.held.contains(&to) {
            self.held.push(to);
        }
        // The record stays until the session opens, so a launch that fails
        // can still resume it later.
        let joining = match self.left.get(&to) {
            Some(left) => Joining::Resume { seen: left.seen },
            None => Joining::Fresh,
        };
        self.undelivered = Some(joining);
        match self.left.get(&to) {
            Some(left) => {
                self.joining = Some(joining);
                self.replaying = true;
                Some(left.session.clone())
            }
            None => {
                self.joining = Some(Joining::Fresh);
                self.replaying = false;
                None
            }
        }
    }

    pub(super) fn replaying(&self) -> bool {
        self.replaying
    }

    /// The resumed session could not be continued; the agent starts a new
    /// one and needs the whole conversation.
    pub(super) fn resume_failed(&mut self) {
        if self.joining.is_some() {
            self.joining = Some(Joining::Fresh);
            self.undelivered = Some(Joining::Fresh);
        }
        self.replaying = false;
    }

    /// The agent that took over, `agent`, opened its session (`loaded` when
    /// it continued one). Prepares its handoff from `entries`, and returns
    /// how much it carries, for the chat to say.
    pub(super) fn opened(
        &mut self,
        agent: Agent,
        loaded: bool,
        entries: &[Entry],
        tool: bool,
        trimmed: &[Trimmed],
    ) -> Option<(Joining, Handoff)> {
        self.replaying = false;
        let joining = match self.joining.take()? {
            Joining::Resume { seen } if loaded => Joining::Resume { seen },
            _ => Joining::Fresh,
        };
        // Its earlier session is continued or replaced now.
        self.left.remove(&agent);
        self.undelivered = Some(joining);
        let budget = self.budget.take().unwrap_or(handoff::BUDGET.into());
        let budget_since = self.budget_since.take().unwrap_or(handoff::BUDGET);
        let others: Vec<Agent> = self
            .held
            .iter()
            .copied()
            .filter(|held| *held != agent)
            .collect();
        let built = match joining {
            Joining::Fresh => handoff::build_with(
                entries,
                Scope::Full {
                    first_prompt: self.first_prompt.as_deref(),
                    first_guest: self.first_guest.as_ref(),
                },
                &others,
                budget,
                handoff::Reading {
                    withdrawals: Some(&self.withdrawals),
                    tool,
                    trimmed: count(trimmed, None),
                },
            ),
            Joining::Resume { seen } => {
                let since = entries.partition_point(|entry| entry.id <= seen);
                // What it saw before it left, it still holds: only what was
                // trimmed since is gone for it.
                let reading = handoff::Reading {
                    withdrawals: Some(&self.withdrawals),
                    tool,
                    trimmed: count(trimmed, Some(seen)),
                };
                handoff::build_with(
                    &entries[since..],
                    Scope::Since,
                    &others,
                    budget_since,
                    reading,
                )
            }
        };
        let Some(built) = built else {
            // Nothing to hand over: it already knows the conversation.
            self.undelivered = None;
            return None;
        };
        self.handoff = Some(built.text.clone());
        Some((joining, built))
    }

    pub(super) fn waiting_for_withdrawal(&self) -> bool {
        self.stop_requested.is_some() || (self.withdrawals.pending && !self.withdrawal_sent)
    }

    pub(super) fn reset_withdrawals(&mut self) {
        self.stop_requested = None;
        self.withdrawals = Withdrawals::default();
        self.withdrawal_sent = false;
        self.first_unheard = None;
    }

    /// Capture the live prompt at Stop, before a late provider update can
    /// change the transcript. Live entries already have stable thread ids.
    pub(super) fn request_stop(&mut self, turn: Option<i64>, entries: &[Entry]) {
        self.stop_requested = turn.map(|id| {
            let prompt = entries
                .iter()
                .rev()
                .take_while(|entry| {
                    !matches!(entry.kind, EntryKind::Turn(_) | EntryKind::Handoff(_))
                })
                .find(|entry| matches!(entry.kind, EntryKind::User { .. }))
                .map(|entry| entry.id);
            (id, prompt)
        });
    }

    /// Return the move to retire only for an answered prompt that carried
    /// its context. A slash command can finish without sending the quote.
    pub(super) fn turn_ended(&mut self, id: i64, end: TurnEnd) -> Option<uuid::Uuid> {
        if std::mem::take(&mut self.withdrawal_sent)
            && matches!(end, TurnEnd::Done | TurnEnd::Limit)
            && !self.lent
        {
            self.withdrawals.pending = false;
            self.first_unheard = None;
        }
        if let Some((requested, prompt)) = self.stop_requested.take()
            && requested == id
            && end == TurnEnd::Cancelled
        {
            self.first_unheard = self.first_unheard.or(prompt);
            self.withdrawals.record(prompt);
        }
        let in_flight = self.in_flight.take();
        if end == TurnEnd::Failed
            || (self.arrival.is_some() && !matches!(end, TurnEnd::Done | TurnEnd::Limit))
        {
            if let Some(text) = in_flight {
                self.handoff.get_or_insert(text);
            }
        } else if self.handoff.is_none() {
            // The handoff, if any, reached it: the agent is caught up.
            self.undelivered = None;
            if in_flight.is_some() {
                return self.arrival.take();
            }
        }
        None
    }

    /// The conversation as an agent that answers one prompt takes it over
    /// from `owner`: handed what `budget` allows of it, or nothing.
    pub(super) fn lend(&self, owner: Agent, budget: Option<Limits>) -> Self {
        let joining = budget.filter(|_| self.started()).map(|_| Joining::Fresh);
        Self {
            before: Some(owner),
            budget,
            first_prompt: self.first_prompt.clone(),
            first_guest: self.first_guest.clone(),
            held: self.held.clone(),
            joining,
            lent: true,
            withdrawals: self.withdrawals.clone(),
            first_unheard: self.first_unheard,
            resumed_history: self.resumed_history,
            undelivered: joining,
            ..Self::default()
        }
    }

    /// `theirs`, lent to `by` with [`Self::lend`], is over: the agent that
    /// lent it hears of what followed in at most `budget` bytes.
    pub(super) fn take_back(&mut self, theirs: Self, by: Agent, budget: usize) {
        self.withdrawals = theirs.withdrawals;
        self.first_unheard = theirs.first_unheard;
        if self.first_prompt.is_none() {
            self.first_prompt = theirs.first_prompt;
            self.first_guest = theirs.first_guest;
        }
        // One still to hear of more than that hears it all.
        if self.undelivered.is_none() {
            self.budget_since = Some(budget);
        }
        if !self.held.contains(&by) {
            self.held.push(by);
        }
    }

    /// Whether a quote this chat was started with still waits to go ahead of
    /// its first prompt. Nothing could make it again.
    pub(super) fn holds_quote(&self) -> bool {
        self.arrival.is_some() || self.waiting_for_first_prompt()
    }

    /// The agent that held the conversation before the current one.
    pub(super) fn before(&self) -> Option<Agent> {
        self.before
    }

    /// `agent` leaves the conversation for another.
    pub(super) fn leaving(&mut self, agent: Option<Agent>) {
        self.before = agent;
    }

    /// A launch quote has no previous agent to reconstruct it from.
    /// A slash command can start a session without sending this quote.
    pub(super) fn waiting_for_first_prompt(&self) -> bool {
        self.handoff.is_some() && self.undelivered.is_none()
    }

    /// The handoff to send ahead of the next prompt, once.
    pub(super) fn take_handoff(&mut self) -> Option<String> {
        self.handoff.take()
    }

    /// A prompt carrying `text` did not reach the agent: the next one
    /// carries it instead.
    pub(super) fn restore_handoff(&mut self, text: String) {
        self.handoff = Some(text);
    }
}

/// How many ids `trimmed` holds, only those after `after` when given.
fn count(trimmed: &[Trimmed], after: Option<EntryId>) -> usize {
    trimmed
        .iter()
        .filter_map(|range| {
            let from = after.map_or(range.from.0, |after| range.from.0.max(after.0 + 1));
            (from <= range.to.0).then(|| range.to.0 - from + 1)
        })
        .map(|ids| usize::try_from(ids).unwrap_or(usize::MAX))
        .fold(0, usize::saturating_add)
}

#[cfg(test)]
mod tests;
