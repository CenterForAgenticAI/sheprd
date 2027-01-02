//! Entry-level delta snapshots for protocol revision 16+.
//!
//! When a revision 16+ client reconnects in the same epoch more than `CATCH_UP`
//! changes behind (or past the server's change log), the server sends a
//! [`DeltaSnapshot`] carrying only the entries created or modified since the
//! client's `base_seq` together with the small non-entry [`TranscriptMeta`].

use serde::{Deserialize, Serialize};

use crate::{
    Activity, ChatService, ConfigOption, Cursor, Entry, EntryId, EntryKind, Error, Modes,
    Permission, PlanEntry, PullRequest, Queued, Result, SessionInfo, SlashCommand, Status,
    Transcript, Turn, Usage, valid_question_answers,
};

/// All non-entry fields of a [`Transcript`].
///
/// Field order is not a wire contract: frames are JSON, read by name, and
/// every field added in a later revision carries a default.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TranscriptMeta {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activities: Vec<Activity>,
    pub agent: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asleep: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_sleep: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit: Option<crate::time_limit::TimeLimit>,
    /// Accepts guarded delivery from a phone's outbox.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prompt_delivery_v1: bool,
    /// Runs the person's commands without the agent ([`crate::Command::RunCommand`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs_commands: bool,
    /// The runner distinguishes personal commands and keeps them out of
    /// agent context. Older runners only advertise `runs_commands`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private_commands: bool,
    /// Last row present when a potentially editing personal command ended.
    /// Its row stays at its start position, before any overlapping checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_stale_through: Option<EntryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<crate::AuthPrompt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inbox: Option<crate::inbox::State>,
    #[serde(default)]
    pub auto_accept: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub briefs: Vec<crate::Brief>,
    /// All prompts up to this entry were agent briefs or automatic updates.
    /// Retained when their entries or brief marks leave the bounded history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_prompts_through: Option<EntryId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<crate::brief::DelegatedTask>,
    /// Immediate creator's opaque chat target. Remains after the initial turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// The creator's conversation, which outlives the program `creator` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator_thread: Option<crate::thread::CreatorThread>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports_to: Option<String>,
    #[serde(default)]
    pub clients: u32,
    #[serde(default)]
    pub commands: Vec<SlashCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<crate::Draft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harnesses: Option<crate::Harnesses>,
    #[serde(default)]
    pub modes: Option<Modes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ChatService>,
    #[serde(default)]
    pub options: Vec<ConfigOption>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub plan: Vec<PlanEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pull_requests: Vec<PullRequest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rail_panels: Vec<crate::RailPanel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktree_rail_panels: Vec<crate::WorktreeRailPanel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktree_reviews: Vec<crate::WorktreeReviewReport>,
    #[serde(default, skip_serializing_if = "crate::RailTabs::is_empty")]
    pub rail_tabs: crate::RailTabs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<crate::Roles>,
    #[serde(default)]
    pub queued: Vec<Queued>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub session: Option<SessionInfo>,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<crate::thread::Thread>,
    #[serde(default)]
    pub turn: Option<Turn>,
    #[serde(default)]
    pub usage: Option<Usage>,
}

/// Entry-level catch-up state bringing a client from `base_seq` to `cursor`
/// within the same epoch without resending unchanged entries.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeltaSnapshot {
    /// The cursor this delta brings the client to.
    pub cursor: Cursor,
    /// The client's `seq` (in `cursor.epoch`) that this delta was computed against.
    pub base_seq: u64,
    /// If entries were truncated after `base_seq`, entries strictly older than
    /// this id were dropped from the live transcript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated_before: Option<EntryId>,
    /// Entries created or modified strictly after `base_seq`, in ascending
    /// [`EntryId`] order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
    /// Current non-entry transcript metadata as of `cursor`.
    pub meta: TranscriptMeta,
}

impl Transcript {
    /// Clones all non-entry fields of this transcript into a [`TranscriptMeta`].
    pub fn meta(&self) -> TranscriptMeta {
        // Exhaustive destructuring ensures any field added to `Transcript` is
        // mirrored in `TranscriptMeta` at compile time.
        let Self {
            activities,
            agent,
            asleep,
            idle_sleep,
            time_limit,
            prompt_delivery_v1,
            runs_commands,
            private_commands,
            checks_stale_through,
            named_model,
            auth,
            auto_accept,
            briefs,
            agent_prompts_through,
            delegation,
            creator,
            creator_thread,
            reports_to,
            clients,
            commands,
            draft,
            entries: _,
            inbox,
            harnesses,
            modes,
            service,
            options,
            permissions,
            plan,
            pull_requests,
            rail_panels,
            worktree_rail_panels,
            worktree_reviews,
            rail_tabs,
            roles,
            queued,
            read_only,
            session,
            status,
            truncated,
            thread,
            turn,
            usage,
        } = self;
        TranscriptMeta {
            activities: activities.clone(),
            agent: agent.clone(),
            asleep: *asleep,
            idle_sleep: *idle_sleep,
            time_limit: *time_limit,
            prompt_delivery_v1: *prompt_delivery_v1,
            runs_commands: *runs_commands,
            private_commands: *private_commands,
            checks_stale_through: *checks_stale_through,
            named_model: named_model.clone(),
            auth: auth.clone(),
            auto_accept: *auto_accept,
            briefs: briefs.clone(),
            agent_prompts_through: *agent_prompts_through,
            delegation: delegation.clone(),
            creator: creator.clone(),
            creator_thread: creator_thread.clone(),
            reports_to: reports_to.clone(),
            clients: *clients,
            commands: commands.clone(),
            draft: draft.clone(),
            harnesses: harnesses.clone(),
            inbox: *inbox,
            modes: modes.clone(),
            service: *service,
            options: options.clone(),
            permissions: permissions.clone(),
            plan: plan.clone(),
            pull_requests: pull_requests.clone(),
            rail_panels: rail_panels.clone(),
            worktree_rail_panels: worktree_rail_panels.clone(),
            worktree_reviews: worktree_reviews.clone(),
            rail_tabs: rail_tabs.clone(),
            roles: roles.clone(),
            queued: queued.clone(),
            read_only: *read_only,
            session: session.clone(),
            status: status.clone(),
            truncated: *truncated,
            thread: thread.clone(),
            turn: *turn,
            usage: usage.clone(),
        }
    }

    /// Replaces all non-entry fields of this transcript from `meta`.
    pub fn apply_meta(&mut self, meta: TranscriptMeta) {
        let TranscriptMeta {
            activities,
            agent,
            asleep,
            idle_sleep,
            time_limit,
            prompt_delivery_v1,
            runs_commands,
            private_commands,
            checks_stale_through,
            named_model,
            auth,
            auto_accept,
            briefs,
            agent_prompts_through,
            delegation,
            creator,
            creator_thread,
            reports_to,
            clients,
            commands,
            draft,
            inbox,
            harnesses,
            modes,
            service,
            options,
            permissions,
            plan,
            pull_requests,
            rail_panels,
            worktree_rail_panels,
            worktree_reviews,
            rail_tabs,
            roles,
            queued,
            read_only,
            session,
            status,
            truncated,
            thread,
            turn,
            usage,
        } = meta;
        self.activities = activities;
        self.agent = agent;
        self.asleep = asleep;
        self.idle_sleep = idle_sleep;
        self.time_limit = time_limit;
        self.prompt_delivery_v1 = prompt_delivery_v1;
        self.runs_commands = runs_commands;
        self.private_commands = private_commands;
        self.checks_stale_through = checks_stale_through;
        self.named_model = named_model;
        self.auth = auth;
        self.auto_accept = auto_accept;
        self.briefs = briefs;
        self.agent_prompts_through = agent_prompts_through;
        self.delegation = delegation;
        self.creator = creator;
        self.creator_thread = creator_thread;
        self.reports_to = reports_to;
        self.clients = clients;
        self.commands = commands;
        self.draft = draft;
        self.harnesses = harnesses;
        self.inbox = inbox;
        self.modes = modes;
        self.service = service;
        self.options = options;
        self.permissions = permissions;
        self.plan = plan;
        self.pull_requests = pull_requests;
        self.rail_panels = rail_panels;
        self.worktree_rail_panels = worktree_rail_panels;
        self.worktree_reviews = worktree_reviews;
        self.rail_tabs = rail_tabs;
        self.roles = roles;
        self.queued = queued;
        self.read_only = read_only;
        self.session = session;
        self.status = status;
        self.truncated = truncated;
        self.thread = thread;
        self.turn = turn;
        self.usage = usage;
    }

    /// Atomically applies `delta` onto this transcript.
    ///
    /// When `preserve_history` is true, entries older than
    /// `delta.truncated_before` are kept (so previously paged backward history
    /// is not evicted). On any validation error, `self` is left unchanged.
    pub fn apply_delta(&mut self, delta: &DeltaSnapshot, preserve_history: bool) -> Result<()> {
        let mut previous: Option<EntryId> = None;
        for entry in &delta.entries {
            if let Some(last) = previous
                && entry.id <= last
            {
                return Err(Error::EntryOrder { id: entry.id, last });
            }
            if let EntryKind::Notice { answers, .. } = &entry.kind
                && !valid_question_answers(answers)
            {
                return Err(Error::QuestionAnswersLimit(entry.id));
            }
            previous = Some(entry.id);
        }
        if let Some(thread) = &delta.meta.thread {
            thread.validate()?;
        }
        if delta.meta.rail_panels.len() > crate::MAX_RAIL_PANELS {
            return Err(Error::RailPanelLimit);
        }
        for panel in &delta.meta.rail_panels {
            panel.validate()?;
        }
        if delta.meta.worktree_rail_panels.len() > crate::MAX_WORKTREE_RAIL_PANELS {
            return Err(Error::RailPanelLimit);
        }
        for panel in &delta.meta.worktree_rail_panels {
            panel.validate()?;
        }
        if delta.meta.worktree_reviews.len() > crate::MAX_WORKTREE_REVIEW_REPORTS {
            return Err(Error::ReviewReportLimit);
        }
        for report in &delta.meta.worktree_reviews {
            report.validate()?;
        }
        if !delta.meta.rail_tabs.fits() {
            return Err(Error::RailTab);
        }

        let was_truncated = self.truncated;
        if !preserve_history && let Some(before) = delta.truncated_before {
            let keep = self.entries.partition_point(|entry| entry.id < before);
            if keep > 0 {
                self.entries.drain(..keep);
            }
        }
        // A truncated or slim-tail client holds a contiguous suffix starting at
        // `window_floor`. Skip mutations strictly older than that floor so a
        // compacted older entry cannot punch a gap ahead of the loaded window.
        let window_floor = was_truncated
            .then(|| self.entries.first().map(|entry| entry.id))
            .flatten();
        for entry in &delta.entries {
            if window_floor.is_some_and(|floor| entry.id < floor) {
                continue;
            }
            if self.entries.last().is_some_and(|last| entry.id > last.id) {
                self.entries.push(entry.clone());
            } else {
                match self
                    .entries
                    .binary_search_by_key(&entry.id, |existing| existing.id)
                {
                    Ok(index) => self.entries[index] = entry.clone(),
                    Err(index) => self.entries.insert(index, entry.clone()),
                }
            }
        }
        self.apply_meta(delta.meta.clone());
        if delta.truncated_before.is_some() || was_truncated {
            self.truncated = true;
        }
        Ok(())
    }
}
