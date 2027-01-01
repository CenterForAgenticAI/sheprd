//! What a sleeping chat leaves for the updated program that takes it over
//! ([`crate::successor`]), and taking it over there.
//!
//! The agent's log and the kept thread hold less than the chat shows: not
//! its pictures' places, panels, pull requests, or settings. So the whole
//! transcript goes, with the little else a sleeping chat still needs. A chat
//! that holds more than that, such as a pull request it watches, waits.

use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    Agent, ByeReason, EndpointId, EntryId, EntryKind, ServerMessage, Setting, Transcript,
};

use super::{Session, Update, thread};

const VERSION: u8 = 1;

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Handover {
    version: u8,
    agent: Agent,
    /// The agent's session, which the next prompt continues.
    session: String,
    transcript: Transcript,
    /// A model chosen by the role stays temporary when the chat wakes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role_model: Option<Setting>,
    thread: thread::Carried,
    /// Whether the notice under a continued conversation was decided.
    divided: bool,
    /// The chat that lists the pull requests this one works on.
    parent: Option<EndpointId>,
    /// The chat that hears when this one is closed.
    #[serde(default)]
    creator: Option<super::briefs::HeldCreator>,
    pod_opted_out: bool,
    /// Pull requests the person stopped watching.
    muted: Vec<String>,
}

impl Handover {
    pub(crate) fn agent(&self) -> Agent {
        self.agent
    }

    pub(crate) fn session(&self) -> &str {
        &self.session
    }

    #[cfg(test)]
    pub(super) fn held_creator(&self) -> Option<&super::briefs::HeldCreator> {
        self.creator.as_ref()
    }

    pub(crate) fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.version == VERSION
                && sheprd_chat_protocol::restore::session_id_is_plain(&self.session),
            "written by an incompatible version"
        );
        Ok(())
    }

    /// The conversation, as a continued session's history.
    pub(crate) fn history(&mut self) -> Transcript {
        Transcript {
            entries: std::mem::take(&mut self.transcript.entries),
            truncated: self.transcript.truncated,
            usage: self.transcript.usage.clone(),
            ..Transcript::default()
        }
    }
}

impl<R: FnMut(Update)> Session<R> {
    /// Whether nothing would be lost if another program took this chat over.
    fn settled(&self) -> bool {
        self.asleep()
            && self.launch.is_none()
            && self.quiet()
            && self.keep.as_ref().is_some_and(super::keep::Keep::kept)
            && self.thread.settled()
            && self.transcript.auth.is_none()
            && self
                .transcript
                .draft
                .as_ref()
                .is_none_or(|draft| draft.text.trim().is_empty())
            && self.deferred.is_empty()
            && self.pending_model.is_none()
            // The successor recovers roles from prompt notes. Even an edit
            // with no visible role change may still need its first prompt.
            && !self.picks.role_pending
            && self.context.pending_role().is_none()
            && self.watches.is_empty()
            && self.briefs.settled()
            // Snoozed, or waiting for a limit to reset: only this program knows.
            && self.inbox.next.is_none()
            && !self.transcript.inbox.is_some_and(|inbox| {
                inbox.limited || inbox.scheduled || inbox.until_ms.is_some()
            })
            && !self.pod.as_ref().is_some_and(|pod| pod.enabled)
            && [
                self.briefs.worker_deadline(),
                self.budget.deadline(),
                self.pictures.deadline(),
                self.recovery.deadline(),
                self.runs.deadline(),
                self.sign_in.next_tick(),
                self.temporary.deadline(),
            ]
            .iter()
            .all(Option::is_none)
    }

    /// What this chat leaves for the program that takes it over, once it
    /// sleeps and holds nothing else.
    pub(crate) fn hand_off(&mut self) -> Option<Handover> {
        if !self.settled() {
            return None;
        }
        let (agent, session) = self.config.harness.zip(self.config.load.clone())?;
        self.unshelve();
        self.keep_entries();
        // Failing to write the thread ends keeping it.
        let keep = self.keep.as_ref()?;
        Some(Handover {
            version: VERSION,
            agent,
            session,
            transcript: self.transcript.clone(),
            role_model: self.picks.role_model.clone(),
            thread: self.thread.carried(|id| keep.saved_id(id)),
            divided: self.divider.is_some(),
            parent: self.briefs.parent.as_ref().map(|p| p.endpoint().clone()),
            creator: self.held_creator(),
            pod_opted_out: self.pod_opted_out,
            muted: self.watches.muted().to_vec(),
        })
    }

    /// Ends this program's part: its own view closes, while clients see a
    /// lost connection, which they open again.
    pub(crate) fn leave(&mut self) {
        for subscriber in self.subscribers.drain(..) {
            if subscriber.local {
                let _ = subscriber.outbox.try_send(ServerMessage::Bye {
                    reason: ByeReason::Exiting,
                });
            }
        }
    }

    /// Goes on from `handover`, whose [`Handover::history`] this session was
    /// created with and `ids` its entries' ids then, with the agent asleep.
    /// Takes the place of [`Self::start`].
    pub(crate) fn take_over(&mut self, handover: Handover, ids: &[EntryId]) {
        let shown = |old: EntryId| {
            let at = ids.binary_search(&old).ok()?;
            Some(self.transcript.entries.get(at)?.id)
        };
        let Transcript {
            activities,
            auto_accept,
            mut briefs,
            agent_prompts_through,
            checks_stale_through,
            commands,
            creator,
            creator_thread,
            delegation,
            draft,
            idle_sleep,
            inbox,
            modes,
            named_model,
            options,
            plan,
            pull_requests,
            rail_panels,
            rail_tabs,
            session: mut info,
            ..
        } = handover.transcript;
        // Entries of a continued session take new ids.
        briefs.retain_mut(|brief| shown(brief.entry).map(|id| brief.entry = id).is_some());
        let continued = info
            .as_ref()
            .and_then(|info| info.continued)
            .and_then(shown);
        if let Some(info) = &mut info {
            info.continued = continued;
            info.restored_entries = self.restored_entries();
        }
        // A prompt before the retained history precedes every new id.
        let agent_prompts_through =
            agent_prompts_through.map(|old| shown(old).unwrap_or(EntryId(0)));
        let checks_stale_through = checks_stale_through.and_then(shown);
        let transcript = &mut self.transcript;
        transcript.agent_prompts_through = agent_prompts_through;
        transcript.checks_stale_through = checks_stale_through;
        transcript.activities = activities;
        transcript.auto_accept = auto_accept;
        transcript.briefs = briefs;
        transcript.commands = commands;
        transcript.creator = creator;
        transcript.creator_thread = creator_thread;
        transcript.delegation = delegation;
        transcript.draft = draft;
        transcript.inbox = inbox.or(transcript.inbox);
        transcript.modes = modes;
        transcript.named_model = named_model;
        transcript.options = options;
        transcript.plan = plan;
        transcript.pull_requests = pull_requests;
        transcript.rail_panels = rail_panels;
        transcript.rail_tabs = rail_tabs;
        transcript.session = info;
        transcript.status = sheprd_chat_protocol::Status::Idle;
        self.picks.role_model = handover.role_model;
        self.divider = handover.divided.then_some(continued);
        self.thread.carry(handover.thread);
        self.briefs.parent = handover.parent.map(super::pull_requests::Parent::new);
        if let Some(held) = handover.creator {
            self.hold_again(held);
        }
        self.pod_opted_out = handover.pod_opted_out;
        self.watches.mute(handover.muted);
        // The agent's session holds these notes: it is not told again.
        for entry in &self.transcript.entries {
            if let EntryKind::User {
                note: Some(note), ..
            } = &entry.kind
            {
                self.context.heard(note);
            }
        }
        self.keep_recovered();
        self.open_history(&handover.session, false);
        if let Some(minutes) = idle_sleep {
            self.set_idle_sleep(minutes);
        }
        self.stay_asleep();
        self.report_standing();
    }
}
