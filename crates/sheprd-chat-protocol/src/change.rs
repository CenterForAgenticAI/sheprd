//! One step from one transcript to the next, and the reducer every side runs.

use serde::{Deserialize, Serialize};

use crate::{
    Activity, ConfigOption, Entry, EntryId, EntryKind, Error, Harnesses, MAX_ACTIVITIES,
    MAX_PULL_REQUESTS, Modes, Permission, PermissionId, PlanEntry, PullRequest, Queued, Result,
    SessionInfo, SlashCommand, Status, ToolStatus, Transcript, Turn, Usage, valid_question_answers,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "change")]
pub enum Change {
    Inbox {
        state: crate::inbox::State,
    },
    /// A new entry after every existing one.
    Push {
        entry: Entry,
    },
    /// More text for a user, agent, thought, or notice entry.
    Append {
        id: EntryId,
        text: String,
    },
    /// An entry's new content, such as a tool call after an update.
    Replace {
        entry: Entry,
    },
    /// Entries before `before` were dropped to keep the transcript bounded.
    Truncate {
        before: EntryId,
    },
    Status {
        status: Status,
    },
    PermissionAsked {
        permission: Permission,
    },
    /// The request was answered or withdrawn, from whichever client.
    PermissionResolved {
        id: PermissionId,
    },
    Plan {
        plan: Vec<PlanEntry>,
    },
    Modes {
        modes: Option<Modes>,
    },
    CurrentMode {
        id: String,
    },
    Options {
        options: Vec<ConfigOption>,
    },
    /// A prompt turn started, or the running one ended.
    Turn {
        turn: Option<Turn>,
    },
    Queue {
        queued: Vec<Queued>,
    },
    Clients {
        count: u32,
    },
    Session {
        session: Option<SessionInfo>,
    },
    Commands {
        commands: Vec<SlashCommand>,
    },
    Usage {
        usage: Option<Usage>,
    },
    /// Permission requests are now answered without asking, or asked again.
    AutoAccept {
        on: bool,
    },
    /// A sub-agent or background shell started, or what is known of one
    /// changed; it replaces the activity with the same call id.
    Activity {
        activity: Activity,
    },
    /// The agents the chat may still switch to, or `None` once it may not.
    Harnesses {
        harnesses: Option<Harnesses>,
    },
    /// The agent worked on a pull request: it is added, or what it did is
    /// added to the one with the same repository and number.
    PullRequest {
        pull_request: PullRequest,
    },
    /// A user entry already pushed turns out to be another agent's brief.
    Brief {
        brief: crate::Brief,
    },
    /// The thread's segments changed: an agent took over, or its session
    /// or model is now known.
    Thread {
        thread: crate::thread::Thread,
    },
    /// A composer changed the chat's unsent text (revision 7).
    Draft {
        draft: crate::Draft,
    },
    /// Agent authentication state changed (revision 9).
    Auth {
        auth: Option<crate::AuthPrompt>,
    },
    /// An agent added or updated a panel in the chat right sidebar (revision 10).
    RailPanelUpsert {
        panel: Box<crate::RailPanel>,
    },
    /// An agent removed a panel from the chat right sidebar (revision 10).
    RailPanelRemove {
        id: String,
    },
    /// The worktree's shared right-sidebar panels changed (revision 11).
    WorktreeRailPanels {
        panels: Vec<crate::WorktreeRailPanel>,
    },
    /// The worktree's shared agent review reports changed (revision 25).
    WorktreeReviews {
        reports: Vec<crate::WorktreeReviewReport>,
    },
    /// The agent wrote a tab in the chat right sidebar (revision 19).
    RailTabWrite {
        tab: Box<crate::RailTab>,
    },
    /// The person closed a tab (revision 19).
    RailTabClose {
        id: String,
    },
    /// The person opened a closed tab again (revision 19).
    RailTabReopen {
        id: String,
    },
    /// The person picked another role for the agent, or none (revision 22).
    Roles {
        roles: crate::Roles,
    },
    /// The person turned the tabs on or off (revision 19).
    RailTabsOn {
        on: bool,
    },
    /// The idle agent went to sleep, or is starting again (revision 20).
    Asleep {
        on: bool,
    },
    /// A client changed the idle minutes before the agent sleeps (revision 20).
    IdleSleep {
        minutes: u32,
    },
    /// Another chat now waits for this one's report, or no longer does
    /// (revision 21).
    ReportsTo {
        target: Option<String>,
    },
    /// The chat's time limit was set, changed, reached, or lifted (revision 24).
    TimeLimit {
        limit: Option<crate::time_limit::TimeLimit>,
    },
}

impl Transcript {
    /// Applies `change`, or leaves the transcript as it was and reports why it
    /// does not fit.
    pub fn apply(&mut self, change: &Change) -> Result<()> {
        if let Change::Push { entry } | Change::Replace { entry } = change
            && let EntryKind::Notice { answers, .. } = &entry.kind
            && !valid_question_answers(answers)
        {
            return Err(Error::QuestionAnswersLimit(entry.id));
        }
        match change {
            Change::Inbox { state } => self.inbox = Some(*state),
            Change::Push { entry } => {
                if let Some(last) = self.last_entry_id()
                    && entry.id <= last
                {
                    return Err(Error::EntryOrder { id: entry.id, last });
                }
                if matches!(entry.kind, EntryKind::User { .. })
                    && let Some(task) = self.delegation.as_mut()
                    && std::mem::replace(&mut task.prompted, true)
                {
                    self.delegation = None;
                }
                // Whoever wrote in an automation's turn waits for it. Kept
                // on the turn, as a long transcript drops its entries.
                if let EntryKind::User { text, guest, .. } = &entry.kind
                    && let Some(turn) = self.turn.as_mut()
                    && (guest.is_some() || crate::Automatic::of(text).is_none())
                {
                    turn.automated = false;
                }
                self.entries.push(entry.clone());
            }
            Change::Append { id, text } => {
                let index = self.position(*id).ok_or(Error::UnknownEntry(*id))?;
                self.entries[index]
                    .kind
                    .text_mut()
                    .ok_or(Error::NotText(*id))?
                    .push_str(text);
            }
            Change::Replace { entry } => {
                let index = self
                    .position(entry.id)
                    .ok_or(Error::UnknownEntry(entry.id))?;
                // Clipping old output also replaces the row. Only the transition
                // to a finished command can invalidate overlapping checks.
                if let EntryKind::Tool(tool) = &entry.kind
                    && tool.is_user_command()
                    && matches!(tool.status, ToolStatus::Completed | ToolStatus::Failed)
                    && let EntryKind::Tool(previous) = &self.entries[index].kind
                    && previous.is_user_command()
                    && matches!(
                        previous.status,
                        ToolStatus::Pending | ToolStatus::InProgress
                    )
                    && crate::proof::may_edit(tool)
                {
                    self.checks_stale_through = self.entries.last().map(|last| last.id);
                }
                self.entries[index] = entry.clone();
            }
            Change::Truncate { before } => {
                let keep = self.entries.partition_point(|entry| entry.id < *before);
                if keep > 0 {
                    self.agent_prompts_through = self.agent_prompt_history(keep);
                    self.entries.drain(..keep);
                    self.truncated = true;
                }
                self.drop_briefs_before(*before);
            }
            Change::Status { status } => {
                self.status = status.clone();
                self.settle_named_model();
            }
            Change::PermissionAsked { permission } => {
                if self
                    .permissions
                    .iter()
                    .any(|known| known.id == permission.id)
                {
                    return Err(Error::DuplicatePermission(permission.id));
                }
                self.permissions.push(permission.clone());
            }
            Change::PermissionResolved { id } => {
                let index = self
                    .permissions
                    .iter()
                    .position(|permission| permission.id == *id)
                    .ok_or(Error::UnknownPermission(*id))?;
                self.permissions.remove(index);
            }
            Change::Plan { plan } => self.plan.clone_from(plan),
            Change::Modes { modes } => self.modes.clone_from(modes),
            Change::CurrentMode { id } => {
                self.modes
                    .as_mut()
                    .ok_or(Error::NoModes)?
                    .current
                    .clone_from(id);
            }
            Change::Options { options } => {
                self.options.clone_from(options);
                self.settle_named_model();
            }
            Change::Turn { turn } => self.turn = *turn,
            Change::Queue { queued } => self.queued.clone_from(queued),
            Change::Clients { count } => self.clients = *count,
            Change::Session { session } => self.session.clone_from(session),
            Change::Commands { commands } => self.commands.clone_from(commands),
            Change::Usage { usage } => self.usage.clone_from(usage),
            Change::AutoAccept { on } => self.auto_accept = *on,
            Change::Activity { activity } => self.record(activity)?,
            Change::Harnesses { harnesses } => self.harnesses.clone_from(harnesses),
            Change::PullRequest { pull_request } => self.add_pull_request(pull_request)?,
            Change::Brief { brief } => self.add_brief(*brief)?,
            Change::Thread { thread } => {
                thread.validate()?;
                self.thread = Some(thread.clone());
            }
            Change::Draft { draft } => self.draft = Some(draft.clone()),
            Change::Auth { auth } => self.auth.clone_from(auth),
            Change::RailPanelUpsert { panel } => self.upsert_rail_panel(panel)?,
            Change::RailPanelRemove { id } => {
                self.rail_panels.retain(|panel| panel.id != *id);
            }
            Change::WorktreeRailPanels { panels } => {
                if panels.len() > crate::MAX_WORKTREE_RAIL_PANELS {
                    return Err(Error::RailPanelLimit);
                }
                for entry in panels {
                    entry.validate()?;
                }
                self.worktree_rail_panels.clone_from(panels);
            }
            Change::WorktreeReviews { reports } => {
                if reports.len() > crate::MAX_WORKTREE_REVIEW_REPORTS {
                    return Err(Error::ReviewReportLimit);
                }
                for report in reports {
                    report.validate()?;
                }
                self.worktree_reviews.clone_from(reports);
            }
            Change::RailTabWrite { tab } => self.rail_tabs.write(tab)?,
            Change::RailTabClose { id } => self.rail_tabs.close(id),
            Change::RailTabReopen { id } => self.rail_tabs.reopen(id)?,
            Change::Roles { roles } => {
                if !roles.is_valid() {
                    return Err(Error::Roles);
                }
                self.roles = Some(roles.clone());
            }
            Change::RailTabsOn { on } => self.rail_tabs.on = *on,
            Change::Asleep { on } => self.asleep = *on,
            Change::IdleSleep { minutes } => self.idle_sleep = Some(*minutes),
            Change::TimeLimit { limit } => self.time_limit = *limit,
            Change::ReportsTo { target } => self.reports_to.clone_from(target),
        }
        Ok(())
    }

    /// Inserts or replaces an agent-authored rail panel by its stable `id`.
    fn upsert_rail_panel(&mut self, panel: &crate::RailPanel) -> Result<()> {
        panel.validate()?;
        if let Some(existing) = self
            .rail_panels
            .iter_mut()
            .find(|existing| existing.id == panel.id)
        {
            existing.clone_from(panel);
            return Ok(());
        }
        if self.rail_panels.len() >= crate::MAX_RAIL_PANELS {
            return Err(Error::RailPanelLimit);
        }
        self.rail_panels.push(panel.clone());
        Ok(())
    }

    /// Adds `pull`, or its actions to the one already kept.
    fn add_pull_request(&mut self, pull: &PullRequest) -> Result<()> {
        if !pull.fits() {
            return Err(Error::PullRequest);
        }
        if let Some(known) = self.pull_requests.iter_mut().find(|known| known.is(pull)) {
            known.record(&pull.actions);
            return Ok(());
        }
        if self.pull_requests.len() >= MAX_PULL_REQUESTS {
            return Err(Error::PullRequestLimit);
        }
        self.pull_requests.push(pull.clone());
        Ok(())
    }

    /// Replaces the activity with the same call id, or adds it, making room
    /// by dropping the oldest that has ended.
    fn record(&mut self, activity: &Activity) -> Result<()> {
        if !activity.fits() {
            return Err(Error::ActivityText);
        }
        if let Some(known) = self
            .activities
            .iter_mut()
            .find(|known| known.call_id == activity.call_id)
        {
            known.clone_from(activity);
            return Ok(());
        }
        if self.activities.len() >= MAX_ACTIVITIES {
            let ended = self
                .activities
                .iter()
                .position(|known| !known.is_running())
                .ok_or(Error::ActivityLimit)?;
            self.activities.remove(ended);
        }
        self.activities.push(activity.clone());
        Ok(())
    }
}
