//! Concept 05 Command Deck state: quick-filter chips, attention-first ordering,
//! rich row metadata (project, host, PR pill, elapsed time, chat snippet), and
//! inline permission/question answering for blocked agents.

use super::{Action, Entry, Palette, Selection, search};
use crate::{
    NavigationTarget, SheprdWindow,
    chat::{Surface as ChatSurface, Target as ChatTarget},
    config::Theme,
    i18n::{Localize, fl},
    icons::AgentIcon,
    notifications::safe_text,
    pull_request::Tone as PrTone,
};
use gpui::{Context, SharedString};
use sheprd_chat_protocol::{
    Command as ChatCommand, EntryKind, Permission, PermissionId, Transcript,
};
use sheprd_client::protocol::AgentStatus;
use std::collections::{HashMap, HashSet};

/// Maximum active project/repo chips shown in the quick-filter strip.
const MAX_PROJECT_CHIPS: usize = 5;
/// Maximum characters shown for a row's snippet or pending question title.
const SNIPPET_LIMIT: usize = 160;
/// Maximum characters shown on an inline action button.
const BUTTON_LABEL_LIMIT: usize = 36;
/// Maximum inline action buttons rendered on a blocked row.
const MAX_INLINE_OPTIONS: usize = 2;

/// One-click filter in the Command Deck chip strip below the search field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum QuickFilter {
    #[default]
    All,
    NeedsYou,
    Working,
    Project(String),
}

impl QuickFilter {
    pub(super) fn accepts(&self, entry: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::NeedsYou => entry.status == Some(AgentStatus::Blocked),
            Self::Working => entry.status == Some(AgentStatus::Working),
            Self::Project(project) => entry.deck.project.as_deref() == Some(project.as_str()),
        }
    }
}

/// An active project/repo chip shown in the Command Deck chip strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectChip {
    pub(super) name: SharedString,
    pub(super) blocked: usize,
    pub(super) working: usize,
}

/// Live counts driving the Command Deck chip strip and footer hints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct DeckCounts {
    pub(super) agents: usize,
    pub(super) blocked: usize,
    pub(super) working: usize,
    pub(super) has_inline_prompts: bool,
}

/// Pull-request readiness pill attached to a workspace or agent row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PrPill {
    pub(super) label: SharedString,
    pub(super) tone: PrTone,
    pub(super) ready: bool,
}

impl PrPill {
    pub(super) fn of(pr: &crate::pull_request::PullRequest) -> Self {
        let tone = pr.tone();
        Self {
            label: format!("#{}", pr.number).into(),
            tone,
            ready: tone == PrTone::Ready,
        }
    }

    fn number(&self) -> Option<u64> {
        self.label.strip_prefix('#')?.parse().ok()
    }
}

/// One compact action button rendered inline on a blocked agent row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InlineOption {
    pub(super) label: SharedString,
    /// Highlighted as the primary accept/allow action (also triggered by `Y`).
    pub(super) primary: bool,
    pub(super) command: ChatCommand,
}

/// Timestamp driving a row's live elapsed or relative age label, formatted
/// when painted so timers stay current while the Command Deck remains open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowTime {
    /// Active turn running since `started_ms` (Unix ms): formatted as elapsed duration.
    Running { started_ms: u64 },
    /// Last completed turn or activity at `at_ms` (Unix ms): formatted as relative age.
    Since { at_ms: u64 },
}

impl RowTime {
    pub(super) fn format(self, now_ms: u64) -> SharedString {
        match self {
            Self::Running { started_ms } => {
                crate::chat::format_duration(now_ms.saturating_sub(started_ms)).into()
            }
            Self::Since { at_ms } => crate::ago::text(now_ms.saturating_sub(at_ms) / 1000).into(),
        }
    }
}

/// Structured pending permission or question known from an attached chat pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InlinePrompt {
    pub(super) chat_pane_id: String,
    /// Exact chat target captured when the prompt was read, preventing an
    /// approval from ever reaching a different host or replacement chat.
    pub(super) target: ChatTarget,
    /// Owning Herdr 1 endpoint ID for `Action::Go` rows (`None` for core rows,
    /// whose `target.surface` and `target.pane_id` are already host-scoped).
    pub(super) endpoint: Option<String>,
    pub(super) permission_id: PermissionId,
    pub(super) title: SharedString,
    pub(super) options: Vec<InlineOption>,
}

impl InlinePrompt {
    /// The primary accept/allow option triggered by pressing `Y`.
    pub(super) fn primary_option(&self) -> Option<&InlineOption> {
        self.options.iter().find(|option| option.primary)
    }
}

/// High-signal Command Deck metadata prepared for one palette row.
#[derive(Clone, Default)]
pub(super) struct RowMeta {
    pub(super) agent_icon: Option<AgentIcon>,
    /// Worktree / workspace label for agent rows so the row identifies where
    /// the agent is working at a glance.
    pub(super) workspace: Option<SharedString>,
    pub(super) project: Option<SharedString>,
    /// Populated only when more than one host is configured.
    pub(super) host: Option<SharedString>,
    pub(super) pr: Option<PrPill>,
    /// The numbers of every pull request the row's space holds.
    pub(super) pulls: Vec<u64>,
    pub(super) time: Option<RowTime>,
    pub(super) snippet: Option<SharedString>,
    pub(super) inline_prompt: Option<InlinePrompt>,
    /// True right after an inline answer was sent, before the daemon echoes it.
    pub(super) answered: bool,
    /// Recency stamp for breaking ties among same-status agents.
    pub(super) recency: u64,
}

/// Deterministic project hue, inked to read crisply on the active theme.
pub(super) fn project_color(name: &str, theme: &Theme) -> u32 {
    let hues = [
        theme.palette[4],
        theme.palette[5],
        theme.palette[6],
        theme.palette[2],
        theme.palette[3],
    ];
    let hash = name.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31)
            .wrapping_add(u32::from(byte.to_ascii_lowercase()))
    });
    theme.ink(hues[hash as usize % hues.len()])
}

/// Attention tier for empty-query Command Deck ordering: blocked agents rise
/// first, then working, done, idle, and finally non-agent rows in entry order.
fn attention_tier(status: Option<AgentStatus>) -> u8 {
    match status {
        Some(AgentStatus::Blocked) => 0,
        Some(AgentStatus::Working) => 1,
        Some(AgentStatus::Done) => 2,
        Some(AgentStatus::Idle) => 3,
        Some(AgentStatus::Unknown) | None => 4,
    }
}

/// Orders `hits` attention-first while preserving original relative order for
/// non-agent rows, and recomputes indentation so a row nests only beneath an
/// ancestor that actually precedes it.
pub(super) fn attention_sort(entries: &[Entry], hits: &mut [search::Hit]) {
    hits.sort_by_key(|hit| {
        let entry = &entries[hit.index];
        let tier = attention_tier(entry.status);
        let recency = if tier < 4 { entry.deck.recency } else { 0 };
        (tier, std::cmp::Reverse(recency))
    });
    let mut position = HashMap::with_capacity(hits.len());
    for (row, hit) in hits.iter().enumerate() {
        position.insert(hit.index, row);
    }
    for (row, hit) in hits.iter_mut().enumerate() {
        let mut depth = 0;
        let mut current = hit.index;
        while let Some(parent) = entries[current].parent {
            if position
                .get(&parent)
                .is_some_and(|parent_row| *parent_row < row)
            {
                depth += 1;
                current = parent;
            } else {
                break;
            }
        }
        hit.depth = depth;
    }
}

/// Counts active agents and inline-approvable prompts across `entries`.
pub(super) fn counts(entries: &[Entry]) -> DeckCounts {
    let mut result = DeckCounts::default();
    for entry in entries {
        if let Some(status) = entry.status {
            result.agents += 1;
            match status {
                AgentStatus::Blocked => result.blocked += 1,
                AgentStatus::Working => result.working += 1,
                _ => {}
            }
        }
        if entry
            .deck
            .inline_prompt
            .as_ref()
            .and_then(InlinePrompt::primary_option)
            .is_some()
        {
            result.has_inline_prompts = true;
        }
    }
    result
}

/// Extracts up to [`MAX_PROJECT_CHIPS`] distinct active project/repo chips
/// from workspace and agent rows, prioritized by attention.
pub(super) fn project_chips(entries: &[Entry]) -> Vec<ProjectChip> {
    let mut order: Vec<String> = Vec::new();
    let mut stats: HashMap<String, (usize, usize, usize)> = HashMap::new();
    for entry in entries {
        if !matches!(entry.action, Action::Go { .. } | Action::Core { .. }) {
            continue;
        }
        let Some(project) = entry.deck.project.as_deref() else {
            continue;
        };
        if project.trim().is_empty() {
            continue;
        }
        let stat = stats.entry(project.to_owned()).or_insert_with(|| {
            order.push(project.to_owned());
            (0, 0, 0)
        });
        stat.2 += 1;
        match entry.status {
            Some(AgentStatus::Blocked) => stat.0 += 1,
            Some(AgentStatus::Working) => stat.1 += 1,
            _ => {}
        }
    }
    order.sort_by_key(|name| {
        let (blocked, working, total) = stats.get(name).copied().unwrap_or_default();
        (
            std::cmp::Reverse(blocked),
            std::cmp::Reverse(working),
            std::cmp::Reverse(total),
        )
    });
    order.truncate(MAX_PROJECT_CHIPS);
    order
        .into_iter()
        .map(|name| {
            let (blocked, working, _) = stats.get(&name).copied().unwrap_or_default();
            ProjectChip {
                name: name.into(),
                blocked,
                working,
            }
        })
        .collect()
}

/// Builds an [`InlinePrompt`] from a chat pane's oldest pending permission,
/// returning `None` when the chat is read-only or the permission was already
/// answered inline.
pub(super) fn inline_prompt_from_permission(
    chat_pane_id: &str,
    target: ChatTarget,
    endpoint: Option<String>,
    permission: &Permission,
    read_only: bool,
    answered: &HashSet<(String, PermissionId)>,
) -> (Option<InlinePrompt>, bool) {
    if read_only {
        return (None, false);
    }
    if answered.contains(&(chat_pane_id.to_owned(), permission.id)) {
        return (None, true);
    }
    let title_source = permission
        .question
        .as_ref()
        .map(|question| question.text.as_str())
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(&permission.title);
    let title: SharedString = one_line(title_source, SNIPPET_LIMIT).into();
    let options = if let Some(question) = &permission.question {
        if question.multiple || question.options.is_empty() {
            Vec::new()
        } else {
            question
                .options
                .iter()
                .take(MAX_INLINE_OPTIONS)
                .enumerate()
                .map(|(index, option)| InlineOption {
                    label: one_line(&option.label, BUTTON_LABEL_LIMIT).into(),
                    primary: index == 0,
                    command: ChatCommand::AnswerQuestion {
                        permission: permission.id,
                        answers: vec![option.label.clone()],
                    },
                })
                .collect()
        }
    } else {
        permission_options(permission)
    };
    if options.is_empty() {
        return (None, false);
    }
    (
        Some(InlinePrompt {
            chat_pane_id: chat_pane_id.to_owned(),
            target,
            endpoint,
            permission_id: permission.id,
            title,
            options,
        }),
        false,
    )
}

fn permission_options(permission: &Permission) -> Vec<InlineOption> {
    if permission.options.is_empty() {
        return Vec::new();
    }
    let mut picked = Vec::with_capacity(MAX_INLINE_OPTIONS);
    if let Some(allow) = permission.allow_option() {
        picked.push(InlineOption {
            label: one_line(&allow.name, BUTTON_LABEL_LIMIT).into(),
            primary: true,
            command: ChatCommand::Answer {
                option: allow.id.clone(),
                permission: permission.id,
            },
        });
        // Prefer another allow variant (e.g. Allow always), else the first alternative.
        let secondary = permission
            .options
            .iter()
            .find(|option| option.id != allow.id && option.kind.allows())
            .or_else(|| {
                permission
                    .options
                    .iter()
                    .find(|option| option.id != allow.id)
            });
        if let Some(option) = secondary {
            picked.push(InlineOption {
                label: one_line(&option.name, BUTTON_LABEL_LIMIT).into(),
                primary: false,
                command: ChatCommand::Answer {
                    option: option.id.clone(),
                    permission: permission.id,
                },
            });
        }
    } else {
        for option in permission.options.iter().take(MAX_INLINE_OPTIONS) {
            picked.push(InlineOption {
                label: one_line(&option.name, BUTTON_LABEL_LIMIT).into(),
                primary: false,
                command: ChatCommand::Answer {
                    option: option.id.clone(),
                    permission: permission.id,
                },
            });
        }
    }
    picked
}

/// Extracts pending prompt, latest snippet, and timestamp from an attached
/// interactive or observed chat pane.
pub(super) fn apply_chat_meta(
    meta: &mut RowMeta,
    target: &ChatTarget,
    endpoint: Option<String>,
    transcript: &Transcript,
    last_activity_ms: Option<u64>,
    answered: &HashSet<(String, PermissionId)>,
) {
    if let Some(permission) = transcript.permissions.first() {
        let title_source = permission
            .question
            .as_ref()
            .map(|q| q.text.as_str())
            .filter(|text| !text.trim().is_empty())
            .unwrap_or(&permission.title);
        let title = one_line(title_source, SNIPPET_LIMIT);
        if !title.is_empty() {
            meta.snippet = Some(title.into());
        }
        let (prompt, was_answered) = inline_prompt_from_permission(
            &target.pane_id,
            target.clone(),
            endpoint,
            permission,
            transcript.read_only,
            answered,
        );
        meta.inline_prompt = prompt;
        meta.answered = was_answered;
    }
    for pull in &transcript.pull_requests {
        if !meta.pulls.contains(&pull.number) {
            meta.pulls.push(pull.number);
        }
    }
    if meta.snippet.is_none() {
        meta.snippet = latest_chat_snippet(transcript);
    }
    if meta.time.is_none() {
        meta.time = chat_row_time(transcript, last_activity_ms);
    }
}

fn latest_chat_snippet(transcript: &Transcript) -> Option<SharedString> {
    for entry in transcript.entries.iter().rev() {
        let raw = match &entry.kind {
            EntryKind::Agent { text } => text.as_str(),
            EntryKind::Tool(tool) => tool.title.as_str(),
            EntryKind::User { text, .. } => text.as_str(),
            EntryKind::Notice { text, .. } => text.as_str(),
            _ => continue,
        };
        let line = one_line(raw, SNIPPET_LIMIT);
        if !line.is_empty() {
            return Some(line.into());
        }
    }
    None
}

fn chat_row_time(transcript: &Transcript, last_activity_ms: Option<u64>) -> Option<RowTime> {
    if let Some(turn) = &transcript.turn {
        return Some(RowTime::Running {
            started_ms: turn.started_ms,
        });
    }
    if let Some(ended_ms) = transcript
        .entries
        .iter()
        .rev()
        .find_map(|entry| match &entry.kind {
            EntryKind::Turn(summary) => summary.ended_ms,
            _ => None,
        })
    {
        return Some(RowTime::Since { at_ms: ended_ms });
    }
    last_activity_ms.map(|at_ms| RowTime::Since { at_ms })
}

/// Sanitizes daemon/chat text into a single bounded line.
pub(super) fn one_line(text: &str, limit: usize) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    safe_text(first, limit)
}

impl SheprdWindow {
    /// Selects a Command Deck quick-filter chip and re-ranks immediately.
    pub(super) fn set_palette_quick_filter(
        &mut self,
        quick_filter: QuickFilter,
        cx: &mut Context<Self>,
    ) {
        if let Some(palette) = &mut self.menu.palette {
            palette.quick_filter =
                if palette.quick_filter == quick_filter && quick_filter != QuickFilter::All {
                    QuickFilter::All
                } else {
                    quick_filter
                };
            palette.restore = None;
        }
        self.rank_palette(Selection::First, cx);
    }

    /// Snapshot of attached chat transcript revisions so `refresh_palette`
    /// picks up newly arrived or resolved inline permissions while open.
    pub(super) fn palette_chat_revisions(&self) -> Vec<(String, u64, u64)> {
        self.chats
            .panes()
            .map(|pane| {
                let (snapshots, revision) = pane.session.changes();
                (pane.target.pane_id.clone(), snapshots, revision)
            })
            .collect()
    }

    /// Enriches prepared palette entries with Command Deck metadata from
    /// already-held window state (chats, PR cache, multi-host labels, recency,
    /// and coordinator-aware agent icons). Never blocks or queries daemons.
    pub(super) fn enrich_palette_entries(
        &self,
        entries: &mut [Entry],
        answered: &HashSet<(String, PermissionId)>,
        cx: &gpui::App,
    ) {
        let multi_host = self.endpoints.len() > 1;
        let style = &self.config.sidebar_style;
        self.enrich_palette_pulls(entries, cx);

        for entry in entries.iter_mut() {
            match &entry.action {
                Action::Go {
                    endpoint, target, ..
                } => {
                    let Some(ep_index) = self.endpoints.iter().position(|ep| ep.id == *endpoint)
                    else {
                        continue;
                    };
                    let ep = &self.endpoints[ep_index];
                    if multi_host {
                        entry.deck.host = Some(ep.label.clone().into());
                    }
                    let live = if ep_index == self.selected_endpoint {
                        &self.live
                    } else {
                        &ep.live
                    };
                    let Some(snapshot) = live.snapshot.as_deref() else {
                        continue;
                    };
                    let workspace_id = match target {
                        NavigationTarget::Workspace(id) => Some(id.as_str()),
                        NavigationTarget::Tab(id) => snapshot
                            .tabs
                            .iter()
                            .find(|tab| tab.tab_id == *id)
                            .map(|tab| tab.workspace_id.as_str()),
                        NavigationTarget::Pane(id) => snapshot
                            .panes
                            .iter()
                            .find(|pane| pane.pane_id == *id)
                            .map(|pane| pane.workspace_id.as_str()),
                    };
                    if let Some(workspace) = workspace_id.and_then(|id| {
                        snapshot
                            .workspaces
                            .iter()
                            .find(|workspace| workspace.workspace_id == id)
                    }) {
                        if matches!(target, NavigationTarget::Pane(_))
                            && !workspace.label.trim().is_empty()
                        {
                            entry.deck.workspace = Some(workspace.label.clone().into());
                        }
                        if entry.deck.project.is_none() {
                            entry.deck.project = workspace_project_label(workspace);
                        }
                        entry.deck.pr = self.lookup_workspace_pr(ep_index, workspace);
                        if let Some(number) = entry.deck.pr.as_ref().and_then(PrPill::number)
                            && !entry.deck.pulls.contains(&number)
                        {
                            entry.deck.pulls.push(number);
                        }
                    }
                    if let NavigationTarget::Pane(pane_id) = target {
                        if let Some(agent) = snapshot
                            .agents
                            .iter()
                            .find(|agent| agent.pane_id == *pane_id)
                        {
                            entry.deck.agent_icon =
                                Some(crate::sidebar::agent_icon(agent, snapshot, style));
                            entry.deck.recency = live.agent_recency.of(pane_id);
                        }
                        // Herdr 1 chats in `self.chats` are attached solely to
                        // the selected host; never match another host's pane ID.
                        if ep_index == self.selected_endpoint
                            && let Some(chat) = self.chats.pane(pane_id)
                            && chat.target.surface == ChatSurface::Herdr
                        {
                            apply_chat_meta(
                                &mut entry.deck,
                                &chat.target,
                                Some(endpoint.clone()),
                                chat.session.transcript(),
                                chat.session.last_activity_ms(),
                                answered,
                            );
                        }
                    }
                }
                Action::Core {
                    tab,
                    terminal: Some(terminal),
                } => {
                    let host = self.core_terminals.host_of(*tab);
                    let chat_key = self.core_chat_key(*tab, terminal);
                    let expected_surface = match &host {
                        crate::core_terminals::Host::Local => ChatSurface::Core(terminal.clone()),
                        crate::core_terminals::Host::Remote(_) => ChatSurface::RemoteCore {
                            host: host.clone(),
                            terminal: terminal.clone(),
                        },
                    };
                    if let Some(chat) = self.chats.pane(&chat_key)
                        && chat.target.surface == expected_surface
                    {
                        apply_chat_meta(
                            &mut entry.deck,
                            &chat.target,
                            None,
                            chat.session.transcript(),
                            chat.session.last_activity_ms(),
                            answered,
                        );
                        let agent_name = chat.session.agent().to_ascii_lowercase();
                        let icon = AgentIcon::from_identity(Some(agent_name.as_str()));
                        if icon != AgentIcon::Generic {
                            entry.deck.agent_icon = Some(icon);
                        }
                    }
                    let endpoint_index = match &host {
                        crate::core_terminals::Host::Local => self.core_host(),
                        crate::core_terminals::Host::Remote(scope) => {
                            self.endpoints.iter().position(|ep| ep.id == scope.as_str())
                        }
                    };
                    if let Some(index) = endpoint_index {
                        if multi_host {
                            entry.deck.host = Some(self.endpoints[index].label.clone().into());
                        }
                        if let Some(core) = self.sessions(index).core
                            && let Some(agent) = core
                                .agents
                                .iter()
                                .find(|agent| agent.pane == terminal.as_str())
                        {
                            if entry.deck.agent_icon.is_none() {
                                entry.deck.agent_icon =
                                    Some(AgentIcon::from_identity(agent.identity.as_deref()));
                            }
                            if let Some(workspace) = core.workspace(&agent.workspace) {
                                if !workspace.label.trim().is_empty() {
                                    entry.deck.workspace = Some(workspace.label.clone().into());
                                }
                                let project = workspace
                                    .worktree
                                    .as_ref()
                                    .map(|tree| tree.label.trim())
                                    .filter(|label| !label.is_empty())
                                    .unwrap_or_else(|| workspace.label.trim());
                                if !project.is_empty() {
                                    entry.deck.project = Some(project.to_owned().into());
                                }
                            }
                        }
                    }
                    if entry.status.is_some() && entry.deck.agent_icon.is_none() {
                        entry.deck.agent_icon = Some(AgentIcon::Generic);
                    }
                }
                Action::Project(project) => {
                    entry.deck.project = Some(project.label.clone().into());
                }
                _ => {}
            }
            // Append PR number and pending question/snippet to searchable fields
            // without altering detail's leading byte offsets.
            let extra = [
                entry.deck.pr.as_ref().map(|pr| pr.label.as_ref()),
                entry.deck.snippet.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            if !extra.is_empty() {
                entry.fields.append_context(&extra);
            }
        }
    }

    fn lookup_workspace_pr(
        &self,
        endpoint_index: usize,
        workspace: &sheprd_client::protocol::ClientShellWorkspace,
    ) -> Option<PrPill> {
        let view = self.endpoint_pr_view(endpoint_index)?;
        let input = crate::pull_request::workspace_input(workspace, &view.origin).ok()?;
        let pr = self.menu.pr_cache.peek_input(&view, &input)?;
        Some(PrPill::of(&pr))
    }

    /// Submits an inline answer to a blocked agent's chat without closing the
    /// Command Deck or moving focus away from the user's current pane.
    /// Verifies the owning host and chat target still match, and only marks
    /// the prompt answered when submission succeeds.
    pub(super) fn answer_palette_inline(
        &mut self,
        chat_pane_id: String,
        target: ChatTarget,
        endpoint: Option<String>,
        permission_id: PermissionId,
        command: ChatCommand,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.menu_target_current() {
            if let Some(palette) = &mut self.menu.palette {
                palette.error = Some(fl!("palette-go-to-connection-changed"));
            }
            cx.notify();
            return false;
        }
        if let Some(expected_endpoint) = &endpoint
            && self
                .endpoints
                .get(self.selected_endpoint)
                .is_none_or(|ep| ep.id != *expected_endpoint)
        {
            if let Some(palette) = &mut self.menu.palette {
                palette.error = Some(fl!("palette-go-to-connection-changed"));
            }
            cx.notify();
            return false;
        }
        if let Err(error) = self.chat_send_checked(&chat_pane_id, &target, command, cx) {
            if let Some(palette) = &mut self.menu.palette {
                palette.error = Some(error.localize());
            }
            cx.notify();
            return false;
        }
        let Some(mut palette) = self.menu.palette.take() else {
            return true;
        };
        palette.error = None;
        palette.answered.insert((chat_pane_id, permission_id));
        self.prepare_palette_entries(&mut palette, crate::worktree_notes::Notes::of(cx), cx);
        self.menu.palette = Some(palette);
        self.rank_palette(Selection::Keep, cx);
        cx.notify();
        true
    }

    /// Triggers the primary inline option (`Y`) for the selected blocked row,
    /// or else the first inline-approvable blocked row in the filtered list.
    /// Returns `true` when an answer was sent.
    pub(super) fn approve_palette_blocked(&mut self, cx: &mut Context<Self>) -> bool {
        let target = self.menu.palette.as_ref().and_then(|palette| {
            let from_entry = |entry: &Entry| {
                let prompt = entry.deck.inline_prompt.as_ref()?;
                let option = prompt.primary_option()?;
                Some((
                    prompt.chat_pane_id.clone(),
                    prompt.target.clone(),
                    prompt.endpoint.clone(),
                    prompt.permission_id,
                    option.command.clone(),
                ))
            };
            palette.selected_entry().and_then(from_entry).or_else(|| {
                palette
                    .filtered
                    .iter()
                    .find_map(|hit| from_entry(&palette.entries[hit.index]))
            })
        });
        let Some((chat_pane_id, chat_target, endpoint, permission_id, command)) = target else {
            return false;
        };
        self.answer_palette_inline(
            chat_pane_id,
            chat_target,
            endpoint,
            permission_id,
            command,
            cx,
        )
    }
}

pub(super) fn workspace_project_label(
    workspace: &sheprd_client::protocol::ClientShellWorkspace,
) -> Option<SharedString> {
    let label = workspace
        .worktree
        .as_ref()
        .map(|tree| tree.label.trim())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| workspace.label.trim());
    (!label.is_empty()).then(|| SharedString::from(label.to_owned()))
}

impl Palette {
    /// Whether the currently selected row (or any filtered row when
    /// `any_blocked` is true) has a primary inline option that `Y` can answer.
    pub(super) fn has_inline_approve(&self, any_blocked: bool) -> bool {
        let has_primary = |entry: &Entry| {
            entry
                .deck
                .inline_prompt
                .as_ref()
                .and_then(InlinePrompt::primary_option)
                .is_some()
        };
        if self.selected_entry().is_some_and(has_primary) {
            return true;
        }
        any_blocked
            && self
                .filtered
                .iter()
                .any(|hit| has_primary(&self.entries[hit.index]))
    }

    /// Advances the palette's live-time tick when any displayed row holds an
    /// elapsed turn timer (every second) or relative age (every minute).
    pub(super) fn tick_time(&mut self, now_secs: u64) -> bool {
        let mut has_running = false;
        let mut has_since = false;
        for hit in &self.filtered {
            match self.entries[hit.index].deck.time {
                Some(RowTime::Running { .. }) => {
                    has_running = true;
                    break;
                }
                Some(RowTime::Since { .. }) => has_since = true,
                None => {}
            }
        }
        let due = (has_running && now_secs != self.last_time_tick_secs)
            || (has_since && now_secs / 60 != self.last_time_tick_secs / 60);
        if due {
            self.last_time_tick_secs = now_secs;
        }
        due
    }
}
