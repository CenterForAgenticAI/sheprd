//! One prompt answered by another agent or model
//! ([`sheprd_chat_protocol::Once`]), after which the chat goes back to its
//! own agent.
//!
//! The chat is lent: its agent's process stops, the other one starts in a
//! session of its own, answers the one prompt, and leaves. The chat's agent
//! then continues the session it had, told only what happened meanwhile.
//! What is kept for a later start, the thread's record and the restore
//! record, names the chat's own session throughout, so a chat lost in the
//! middle comes back as it was.
//!
//! A prompt never goes to an agent or model it did not ask for: when the one
//! asked for cannot answer, the prompt is held in the queue and the chat
//! goes back.

use sheprd_chat_protocol::{
    Activity, Agent, Attachment, Change, Command, CommandId, EntryId, HandedOver, NoticeLevel,
    Once, OnceContext, OnceMark, OptionCategory, OptionValue, Origin, PlanEntry, Queued, Rejection,
    Setting, Settings, Status, Transcript, Usage,
    handoff::{self, Limits},
};

use super::{Session, Update, harness::Handover, thread::Thread};

/// What a prompt takes at most of the conversation when it asks for all of
/// it: about 128,000 tokens at four bytes a token. Messages go whole, unless
/// one alone would take a quarter of that.
pub(super) const FULL: Limits = Limits {
    total: 512 * 1024,
    entry: 128 * 1024,
};
/// What the chat's agent is told at most of a prompt it did not answer:
/// about 4,000 tokens, sent with the person's next prompt.
const RETURN_BUDGET: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    /// The other agent starts, and has not been sent the prompt.
    Starting,
    Answering,
    /// The chat's own agent starts again.
    Returning,
}

/// A chat lent to another agent for one prompt, and all it needs to go back.
pub(super) struct Lent {
    /// The chat's own agent.
    agent: Agent,
    /// The agent that answers.
    by: Agent,
    /// The model it was asked to answer with.
    model: Option<String>,
    context: OnceContext,
    /// The queued prompt it answers.
    row: CommandId,
    phase: Phase,
    /// The divider above the prompt was shown, so one follows it.
    began: bool,
    /// How many entries of the conversation it is handed, and left out.
    handed: (usize, usize),
    /// What the session opening must run with before a prompt may go.
    expected: Option<Settings>,
    /// The chat's own session, unless no prompt reached it.
    session: Option<String>,
    /// The session clients were told the chat has, prompted or not.
    shown: Option<String>,
    seen: Option<EntryId>,
    settings: Settings,
    label: Option<String>,
    named_model: Option<String>,
    role_model: Option<Setting>,
    activities: Vec<Activity>,
    plan: Vec<PlanEntry>,
    usage: Option<Usage>,
    /// The chat's own account of the conversation, put aside.
    thread: Thread,
}

impl Lent {
    pub(super) fn agent(&self) -> Agent {
        self.agent
    }

    /// The mode the chat's own agent goes back to.
    #[cfg(test)]
    pub(super) fn mode(&self) -> Option<&str> {
        self.settings.mode.as_deref()
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Queues a prompt that another agent answers, sent once it is its turn.
    pub(super) fn prompt_once(
        &mut self,
        id: CommandId,
        text: String,
        attachments: Vec<Attachment>,
        origin: Option<Origin>,
        once: Once,
    ) -> Result<(), Rejection> {
        // A guest's words are allowed one by one, for the chat's own agent.
        if origin.as_ref().is_some_and(|origin| origin.guest.is_some()) {
            return Err(Rejection::GuestOnly);
        }
        let harnesses = self
            .transcript
            .harnesses
            .as_ref()
            .filter(|harnesses| harnesses.current.is_some())
            .ok_or(Rejection::OnceUnavailable)?;
        if !once.is_valid() {
            return Err(Rejection::OnceUnavailable);
        }
        if once
            .agent
            .is_some_and(|agent| !harnesses.available.contains(&agent))
        {
            return Err(Rejection::AgentMissing);
        }
        self.submit_prompt(id, text, attachments, origin, Some(once))
    }

    /// [`Self::prompt_once`] for words the chat's own agent wrote, which are
    /// marked as such to the person and to the agent that answers.
    pub(super) fn relay_once(
        &mut self,
        id: CommandId,
        text: &str,
        once: Once,
    ) -> Result<(), Rejection> {
        let words = text.trim();
        if words.is_empty() {
            return Err(Rejection::EmptyPrompt);
        }
        // Held rows mean the person's stop stands, whatever runs meanwhile.
        if self.stopped_by_person() || self.holds_prompts() {
            return Err(Rejection::StoppedByPerson);
        }
        let text = format!("{}\n\n{words}", Once::HEADER);
        // Known before it is sent, which marks it as it shows.
        let sum = self.know_report(&text, self.config.harness);
        self.prompt_once(id, text, Vec::new(), None, once)
            .inspect_err(|_| self.forget_report(sum))
    }

    /// Keeps a mode the person picked while another model of the chat's own
    /// agent answers: going back must not undo it, least of all a stricter
    /// one. Another agent's modes are its own, and leave with it.
    pub(super) fn once_mode(&mut self, mode: String) {
        if let Some(lent) = &mut self.once
            && lent.phase != Phase::Returning
            && lent.by == lent.agent
        {
            lent.settings.mode = Some(mode);
        }
    }

    /// Whether another agent has the chat, for one prompt.
    pub(super) fn lent(&self) -> bool {
        self.once
            .as_ref()
            .is_some_and(|lent| lent.phase != Phase::Returning)
    }

    /// The chat's own session while another agent has the chat.
    pub(super) fn once_session(&self) -> Option<String> {
        let lent = self.once.as_ref().filter(|_| self.lent())?;
        lent.shown.clone()
    }

    /// The last entry the chat's own agent knows while another has the chat,
    /// 0 for none; `None` when the chat is not lent.
    pub(super) fn once_unheard(&self) -> Option<EntryId> {
        let lent = self.once.as_ref().filter(|_| self.lent())?;
        let seen = lent.session.as_ref().and(lent.seen).unwrap_or(EntryId(0));
        Some(lent.thread.unheard_after().unwrap_or(seen))
    }

    /// Why `command` cannot run while another agent has the chat: it would
    /// change that agent, which is gone after the prompt, and not the
    /// chat's.
    pub(super) fn refused_while_lent(&self, command: &Command) -> Option<Rejection> {
        if !self.lent() {
            return None;
        }
        match command {
            Command::SetAgent { .. } | Command::SwitchAgent { .. } => Some(Rejection::AgentFixed),
            Command::SetOption { .. } | Command::SetRole { .. } | Command::UpdateRole { .. } => {
                Some(Rejection::NotReady)
            }
            _ => None,
        }
    }

    /// The queued prompt to send now, if any. One that another agent answers
    /// lends the chat first, and is sent once that agent is ready.
    pub(super) fn next_row(&mut self) -> Option<usize> {
        let queued = &self.transcript.queued;
        match &self.once {
            Some(lent) if lent.phase == Phase::Starting => queued
                .iter()
                .position(|queued| queued.id == lent.row && !queued.held),
            Some(_) => None,
            None => {
                let index = queued.iter().position(|queued| !queued.held)?;
                let Some(once) = queued[index].once.clone() else {
                    return Some(index);
                };
                // The chat goes back to the settings its agent confirmed: a
                // mode still being set would be lost with the agent.
                if self.setting_pending() {
                    return None;
                }
                let row = queued[index].clone();
                self.lend(&row, once);
                None
            }
        }
    }

    fn lend(&mut self, row: &Queued, once: Once) {
        if let Some(why) = self.cannot_lend(row, &once) {
            self.hold_queue();
            self.notice(
                NoticeLevel::Warning,
                format!("The prompt for another agent was held: {why}"),
            );
            return;
        }
        let Some((agent, available)) = self
            .config
            .harness
            .zip(self.transcript.harnesses.as_ref())
            .map(|(agent, harnesses)| (agent, harnesses.available.clone()))
        else {
            return;
        };
        let by = once.agent.unwrap_or(agent);
        // Auto-accepting is the person's choice for the chat and stays on
        // through both changes of agent, unless they turn it off meanwhile.
        let mut settings = Settings::of(agent, &self.transcript);
        settings.auto_accept = false;
        settings.model = None;
        let started = self.thread.started();
        self.once = Some(Lent {
            agent,
            by,
            model: once.model.clone(),
            context: once.context,
            row: row.id,
            phase: Phase::Starting,
            began: false,
            handed: (0, 0),
            expected: None,
            session: self
                .acp_session
                .as_ref()
                .filter(|_| started)
                .map(|id| id.0.to_string()),
            shown: self.transcript.session.as_ref().map(|s| s.id.clone()),
            seen: self.transcript.last_entry_id(),
            settings,
            label: self.transcript.model_label(),
            named_model: self.transcript.named_model.clone(),
            role_model: self.picks.role_model.clone(),
            activities: self.transcript.activities.clone(),
            plan: self.transcript.plan.clone(),
            usage: self.transcript.usage.clone(),
            thread: Thread::default(),
        });
        self.switch(by, available, Handover::Lend);
        let Some(model) = once.model else {
            return;
        };
        let mut options = self.transcript.options.clone();
        super::picks::show_model(&mut options, &model);
        if options != self.transcript.options {
            self.emit(Change::Options { options });
        }
        self.pending_model = Some(model);
    }

    /// Why the chat cannot be lent for `row` now, in words for the person.
    fn cannot_lend(&self, row: &Queued, once: &Once) -> Option<String> {
        let agent = &self.config.agent;
        if !row.attachments.iter().all(crate::files::readable) {
            return Some("an attached file is missing.".to_owned());
        }
        let Some(harnesses) = &self.transcript.harnesses else {
            return Some("this chat keeps the agent it started with.".to_owned());
        };
        if let Some(by) = once.agent
            && !harnesses.available.contains(&by)
        {
            return Some(format!("{} is not installed here.", by.display_name()));
        }
        if self.transcript.still_running() > 0 {
            return Some(format!(
                "{agent} still has work running in the background, which would stop. \
                 Send it once that is done."
            ));
        }
        if self.thread.holds_quote() {
            return Some(format!(
                "{agent} has not read the context this chat continues yet. \
                 Send it a message first."
            ));
        }
        let resumes = self.can_load_session
            && self
                .acp_session
                .as_ref()
                .is_some_and(|id| sheprd_chat_protocol::restore::session_id_is_plain(&id.0));
        if self.thread.started() && !resumes {
            return Some(format!(
                "{agent} could not continue its session afterwards."
            ));
        }
        None
    }

    /// Exchanges what the conversation is to each agent for a change of
    /// hands, and returns the session the agent starting now continues.
    pub(super) fn exchange_threads(&mut self, how: Handover, to: Agent) -> Option<String> {
        let lent = self.once.as_mut()?;
        if how == Handover::Lend {
            let budget = match lent.context {
                OnceContext::Prompt => None,
                OnceContext::Short => Some(handoff::BUDGET.into()),
                OnceContext::Full => Some(FULL),
            };
            let theirs = self.thread.lend(lent.agent, budget);
            lent.thread = std::mem::replace(&mut self.thread, theirs);
            return None;
        }
        let theirs = std::mem::replace(&mut self.thread, std::mem::take(&mut lent.thread));
        self.thread.take_back(theirs, lent.by, RETURN_BUDGET);
        let from = lent.session.clone().map(|session| (lent.agent, session));
        self.thread.switch(from, lent.seen, to)
    }

    /// Keeps on the new transcript what belongs to the chat and not to the
    /// process: its panels while it is lent, and, once it is back, what its
    /// agent showed before.
    pub(super) fn keep_shown(&mut self, how: Handover, transcript: &mut Transcript) {
        transcript.rail_panels = std::mem::take(&mut self.transcript.rail_panels);
        transcript.rail_tabs = std::mem::take(&mut self.transcript.rail_tabs);
        transcript.inbox = self.transcript.inbox;
        if how == Handover::Return
            && let Some(lent) = &mut self.once
        {
            transcript.activities = std::mem::take(&mut lent.activities);
            transcript.plan = std::mem::take(&mut lent.plan);
            transcript.usage = lent.usage.take();
            transcript.named_model.clone_from(&lent.named_model);
        }
    }

    /// The settings the session that just opened is given: the chat's own
    /// when it is back, or, for another model of the same agent, all but the
    /// model.
    pub(super) fn once_settings(&mut self) {
        let Some(lent) = &self.once else {
            return;
        };
        if lent.phase == Phase::Returning || lent.by == lent.agent {
            self.config.settings = Some(lent.settings.clone());
        }
        if lent.phase == Phase::Returning {
            self.picks.role_model.clone_from(&lent.role_model);
        }
    }

    /// Notes what the session must run with before a prompt goes to it;
    /// `false` unless the chat is lent or coming back.
    pub(super) fn once_expects(&mut self) -> bool {
        let Some(lent) = &mut self.once else {
            return false;
        };
        // Always carried, if with nothing to set, so the check that ends
        // the carrying is made.
        let carried = self.config.settings.get_or_insert_with(|| Settings {
            agent: self.config.harness.map_or("", Agent::name).to_owned(),
            ..Settings::default()
        });
        if lent.phase == Phase::Returning {
            lent.expected = Some(carried.clone());
            return true;
        }
        let Some(model) = &lent.model else {
            lent.expected = Some(Settings {
                mode: carried.mode.clone(),
                ..Settings::default()
            });
            return true;
        };
        let wanted = self
            .transcript
            .option(OptionCategory::Model)
            .and_then(|option| {
                let choice = option.find_choice(model)?;
                Some(Setting {
                    id: option.id.clone(),
                    value: OptionValue::Choice {
                        id: choice.id.clone(),
                    },
                })
            });
        match wanted {
            Some(setting) => {
                lent.expected = Some(Settings {
                    mode: carried.mode.clone(),
                    options: vec![setting],
                    ..Settings::default()
                });
            }
            // The chat was just told that the agent does not offer it.
            None => self.hold_queue(),
        }
        true
    }

    /// What the session had to end up with, once everything is set. The chat
    /// is its own again when it was coming back.
    pub(super) fn once_expected(&mut self) -> Option<Settings> {
        let expected = self.once.as_mut()?.expected.take();
        if self
            .once
            .as_ref()
            .is_some_and(|lent| lent.phase == Phase::Returning)
        {
            self.once = None;
        }
        expected
    }

    /// The agent that took over opened its session, and is handed `kept`
    /// entries of the conversation; `true` when the chat is lent or coming
    /// back, which says so in its own way.
    pub(super) fn once_handed(&mut self, kept: usize, omitted: usize) -> bool {
        let Some(lent) = &mut self.once else {
            return false;
        };
        if lent.phase != Phase::Returning {
            lent.handed = (kept, omitted);
            return true;
        }
        if !std::mem::take(&mut lent.began) {
            return true;
        }
        let divider = self.projector.handoff(HandedOver {
            from: Some(lent.by),
            kept,
            omitted,
            resumed: true,
            to: lent.agent,
            once: Some(OnceMark::Ended {
                model: lent.label.clone(),
            }),
        });
        self.emit(divider);
        true
    }

    /// The prompt the chat was lent for could not be recorded as sent, so it
    /// did not go. It is held here even when that cannot be saved either, as
    /// the chat would otherwise stay with the other agent; a restart
    /// recovers every waiting prompt held.
    pub(super) fn once_undispatched(&mut self) {
        if !self.lent() {
            return;
        }
        self.hold_queue();
        if self.transcript.queued.iter().any(|queued| !queued.held) {
            let mut queued = self.transcript.queued.clone();
            for waiting in &mut queued {
                waiting.held = true;
            }
            self.queue_changed(queued);
        }
        self.notice(
            NoticeLevel::Warning,
            "The prompt for another agent was held: it could not be saved.".to_owned(),
        );
    }

    /// The prompt the chat was lent for goes now: marks where.
    pub(super) fn once_begins(&mut self) {
        let model = self.transcript.model_label();
        let Some(lent) = &mut self.once else {
            return;
        };
        lent.phase = Phase::Answering;
        lent.began = true;
        let divider = self.projector.handoff(HandedOver {
            from: Some(lent.agent),
            kept: lent.handed.0,
            omitted: lent.handed.1,
            resumed: false,
            to: lent.by,
            once: Some(OnceMark::Began {
                model,
                context: lent.context,
            }),
        });
        self.emit(divider);
    }

    /// Whether the other agent has nothing left to do here: it answered,
    /// could not, or its prompt was withdrawn or held.
    pub(super) fn once_over(&self) -> bool {
        let Some(lent) = &self.once else {
            return false;
        };
        // Going back starts the chat's own agent: not for a chat whose time
        // is up, until the person goes on with it.
        if self.time_is_up() || self.stopping_agent() {
            return false;
        }
        let stopped = matches!(
            self.transcript.status,
            Status::Failed { .. } | Status::Exited { .. }
        );
        match lent.phase {
            Phase::Starting => {
                stopped
                    || !self
                        .transcript
                        .queued
                        .iter()
                        .any(|queued| queued.id == lent.row && !queued.held)
            }
            Phase::Answering => stopped || self.turn.is_none(),
            Phase::Returning => false,
        }
    }

    /// Gives the chat back to its own agent once the other one is done.
    pub(super) fn settle_once(&mut self) {
        if !self.once_over() {
            return;
        }
        let running = self.transcript.still_running();
        if running > 0 {
            self.notice(
                NoticeLevel::Warning,
                format!(
                    "{} answered one prompt only: the {running} background task(s) it left \
                     running were stopped.",
                    self.config.agent
                ),
            );
        }
        let available = self
            .transcript
            .harnesses
            .as_ref()
            .map(|harnesses| harnesses.available.clone())
            .unwrap_or_default();
        let Some(lent) = &mut self.once else {
            return;
        };
        lent.phase = Phase::Returning;
        lent.expected = None;
        let agent = lent.agent();
        self.switch(agent, available, Handover::Return);
    }
}
