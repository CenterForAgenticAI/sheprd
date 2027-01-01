//! Meaningful title and concise live-activity summaries for hosted agent rows.
//!
//! Used by Moonframe's Details -> Agents tab so each entry surfaces what the
//! agent is working on (title + current activity + status) rather than only the
//! vendor name. Every derived string is sanitized, collapsed to one trimmed
//! line, and bounded to respect `luau_window::budget` payload limits.

use crate::{
    chat::view::rail::short_path,
    i18n::fl,
    sidebar::agents::{listed::Listed, state_label_in, status_text},
};
use sheprd_chat_protocol::{
    ATTACHED, EntryKind, PlanStatus, Status, Tool, ToolKind, ToolStatus, Transcript, TurnEnd,
    naming::{self, shorten},
};
use sheprd_client::{
    protocol::AgentStatus,
    text::{caption, unsafe_char},
};

/// Maximum characters kept for a hosted agent's resolved title.
pub(super) const MAX_TITLE: usize = 120;
/// Maximum characters kept for a hosted agent's current-activity summary.
pub(super) const MAX_ACTIVITY: usize = 120;

/// Derived display fields for one hosted agent row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AgentSummary {
    pub(super) title: Option<String>,
    pub(super) activity: Option<String>,
}

/// Computes the best non-redundant title and concise live activity for `agent`.
/// `core_pane_label` is the user-assigned name of a `herdr-core` split pane
/// (from `shown.names` / saved `Location::CoreTerminal`), if any.
pub(super) fn summarize(
    agent: &Listed<'_>,
    core_pane_label: Option<&str>,
    transcript: Option<&Transcript>,
    status: AgentStatus,
) -> AgentSummary {
    let title = resolve_title(agent, core_pane_label, transcript);
    let activity = resolve_activity(agent, transcript, status, title.as_deref());
    AgentSummary { title, activity }
}

/// Sanitizes untrusted text into a single trimmed line of at most `max` chars.
/// Scans only a bounded prefix so pathological payloads stay O(1).
pub(super) fn clean_line(text: &str, max: usize) -> Option<String> {
    if max == 0 {
        return None;
    }
    let scan_bytes = max.saturating_mul(8).max(64);
    let prefix = &text[..text.floor_char_boundary(scan_bytes)];
    let mut collapsed = String::with_capacity(prefix.len().min(max.saturating_mul(2)));
    let mut chars = 0usize;
    let mut pending_space = false;
    let mut overflowed = false;

    for ch in prefix.chars() {
        if ch.is_whitespace() {
            if chars > 0 {
                pending_space = true;
            }
            continue;
        }
        if unsafe_char(ch) {
            continue;
        }
        if pending_space {
            if chars >= max {
                overflowed = true;
                break;
            }
            collapsed.push(' ');
            chars += 1;
            pending_space = false;
        }
        if chars >= max {
            overflowed = true;
            break;
        }
        collapsed.push(ch);
        chars += 1;
    }

    if collapsed.is_empty() {
        return None;
    }
    if overflowed
        || (prefix.len() < text.len()
            && text[prefix.len()..]
                .chars()
                .take(128)
                .any(|c| !c.is_whitespace() && !unsafe_char(c)))
    {
        // Append one sentinel char so `shorten` cuts cleanly with an ellipsis
        // within `max` characters.
        collapsed.push('…');
        return Some(shorten(&collapsed, max));
    }
    Some(collapsed)
}

fn is_vendor_name(candidate: &str, agent: &Listed<'_>, transcript: Option<&Transcript>) -> bool {
    let needle = candidate.trim();
    if needle.is_empty() {
        return true;
    }
    if needle.eq_ignore_ascii_case(agent.name().trim()) {
        return true;
    }
    if agent
        .identity()
        .is_some_and(|id| needle.eq_ignore_ascii_case(id.trim()))
    {
        return true;
    }
    if let Listed::Herdr1 { agent: h1, .. } = agent {
        for raw in [
            h1.display_agent.as_deref(),
            h1.name.as_deref(),
            h1.agent.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if needle.eq_ignore_ascii_case(raw.trim()) {
                return true;
            }
        }
    }
    if let Some(transcript) = transcript
        && !transcript.agent.trim().is_empty()
        && needle.eq_ignore_ascii_case(transcript.agent.trim())
    {
        return true;
    }
    false
}

fn is_generic_tab_label(candidate: &str) -> bool {
    matches!(
        candidate.trim().to_ascii_lowercase().as_str(),
        "terminal" | "shell" | "agent"
    )
}

fn is_bare_status(candidate: &str, status: AgentStatus) -> bool {
    let trimmed = candidate.trim();
    let localized = status_text(status);
    trimmed.eq_ignore_ascii_case(&localized)
        || matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "working" | "blocked" | "done" | "idle" | "unknown"
        )
}

fn accept_title(
    raw: Option<&str>,
    agent: &Listed<'_>,
    transcript: Option<&Transcript>,
) -> Option<String> {
    let unwrapped = caption(raw?)?;
    let cleaned = clean_line(unwrapped, MAX_TITLE)?;
    (!is_vendor_name(&cleaned, agent, transcript)).then_some(cleaned)
}

fn first_user_prompt(agent: &Listed<'_>, transcript: &Transcript) -> Option<String> {
    transcript
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::User { text, files, .. } => {
                let words = naming::without_files(text, *files);
                accept_title(Some(&words), agent, Some(transcript))
            }
            _ => None,
        })
}

fn resolve_title(
    agent: &Listed<'_>,
    core_pane_label: Option<&str>,
    transcript: Option<&Transcript>,
) -> Option<String> {
    let session_title = transcript.and_then(|t| {
        // Codex calls a chat of files alone by their names; a row is not.
        let title = t.session.as_ref().and_then(|s| s.title.as_deref());
        accept_title(
            title.filter(|title| !title.trim_start().starts_with(ATTACHED)),
            agent,
            Some(t),
        )
    });

    match agent {
        Listed::Herdr1 {
            agent: h1,
            snapshot,
        } => {
            let pane_label = snapshot
                .panes
                .iter()
                .find(|pane| pane.pane_id == h1.pane_id)
                .and_then(|pane| accept_title(pane.label.as_deref(), agent, transcript));
            let custom_tab = snapshot
                .tabs
                .iter()
                .find(|tab| tab.tab_id == h1.tab_id && tab.custom_label)
                .and_then(|tab| accept_title(Some(&tab.label), agent, transcript));
            pane_label
                .or(session_title)
                .or_else(|| accept_title(h1.title.as_deref(), agent, transcript))
                .or(custom_tab)
                .or_else(|| accept_title(h1.terminal_title_stripped.as_deref(), agent, transcript))
                .or_else(|| accept_title(h1.terminal_title.as_deref(), agent, transcript))
                .or_else(|| transcript.and_then(|t| first_user_prompt(agent, t)))
                .or_else(|| {
                    agent
                        .place()
                        .and_then(|(_, tab)| accept_title(tab, agent, transcript))
                        .filter(|tab| !is_generic_tab_label(tab))
                })
        }
        Listed::Core(core) => {
            let pane_label = accept_title(core_pane_label, agent, transcript);
            let core_title = accept_title(
                core.info.and_then(|info| info.title.as_deref()),
                agent,
                transcript,
            );
            let tab_label = core
                .session
                .workspace(&core.agent.workspace)
                .and_then(|ws| ws.tabs.iter().find(|tab| tab.id == core.agent.tab))
                .and_then(|tab| accept_title(Some(&tab.label), agent, transcript))
                .filter(|label| !is_generic_tab_label(label));
            pane_label
                .or(session_title)
                .or(core_title)
                .or(tab_label)
                .or_else(|| transcript.and_then(|t| first_user_prompt(agent, t)))
        }
    }
}

fn resolve_activity(
    agent: &Listed<'_>,
    transcript: Option<&Transcript>,
    status: AgentStatus,
    title: Option<&str>,
) -> Option<String> {
    let distinct = |candidate: String| -> Option<String> {
        let cleaned = clean_line(&candidate, MAX_ACTIVITY)?;
        if title.is_some_and(|t| t.eq_ignore_ascii_case(&cleaned)) {
            return None;
        }
        if is_bare_status(&cleaned, status) {
            return None;
        }
        Some(cleaned)
    };

    if let Some(transcript) = transcript {
        return transcript_activity(transcript, status).and_then(distinct);
    }

    match agent {
        Listed::Herdr1 { agent: h1, .. } => {
            let custom_state = (!h1.state_labels.is_empty()).then(|| {
                let label = state_label_in(&h1.state_labels, status, "");
                label.into_owned()
            });
            custom_state.and_then(distinct).or_else(|| {
                let raw = h1
                    .terminal_title_stripped
                    .as_deref()
                    .or(h1.terminal_title.as_deref())?;
                let unwrapped = caption(raw)?;
                let cleaned = clean_line(unwrapped, MAX_ACTIVITY)?;
                if is_vendor_name(&cleaned, agent, None) {
                    return None;
                }
                distinct(cleaned)
            })
        }
        Listed::Core(core) => {
            let raw = core.info.and_then(|info| info.title.as_deref())?;
            let unwrapped = caption(raw)?;
            let cleaned = clean_line(unwrapped, MAX_ACTIVITY)?;
            if is_vendor_name(&cleaned, agent, None) {
                return None;
            }
            distinct(cleaned)
        }
    }
}

fn transcript_activity(transcript: &Transcript, status: AgentStatus) -> Option<String> {
    if !transcript.read_only
        && let Some(permission) = pending_permission_summary(transcript)
    {
        return Some(permission);
    }

    match &transcript.status {
        Status::Failed { message, .. } => {
            return clean_line(message, MAX_ACTIVITY).or_else(|| Some(fl!("chat-status-failed")));
        }
        Status::Exited { message, .. } => {
            return clean_line(message, MAX_ACTIVITY).or_else(|| Some(fl!("chat-status-exited")));
        }
        Status::Working => {
            if let Some(tool) = running_tool_summary(transcript) {
                return Some(tool);
            }
            if let Some(bg) = running_background_summary(transcript) {
                return Some(bg);
            }
            if let Some(plan) = active_plan_step(transcript) {
                return Some(plan);
            }
            if transcript.read_only {
                return None;
            }
            let last_non_notice = transcript
                .entries
                .iter()
                .rev()
                .take_while(|entry| {
                    !matches!(entry.kind, EntryKind::User { .. } | EntryKind::Turn(_))
                })
                .find(|entry| !matches!(entry.kind, EntryKind::Notice { .. }));
            let doing = match last_non_notice {
                Some(entry) if matches!(entry.kind, EntryKind::Agent { .. }) => {
                    fl!("chat-working-writing")
                }
                _ => fl!("chat-working-thinking"),
            };
            return Some(fl!("chat-working-doing", doing = doing));
        }
        Status::Starting => {
            if let Some(bg) = running_background_summary(transcript) {
                return Some(bg);
            }
            return Some(fl!(
                "chat-working-doing",
                doing = fl!("chat-status-starting")
            ));
        }
        Status::Idle => {}
    }

    if transcript.still_running() > 0
        && let Some(bg) = running_background_summary(transcript)
    {
        return Some(bg);
    }

    if status == AgentStatus::Blocked {
        return Some(fl!("chat-needs-input"));
    }

    if transcript.asleep {
        let frozen = fl!("chat-status-frozen");
        return Some(match idle_turn_summary(transcript) {
            Some(last) => format!("{frozen} · {last}"),
            None => frozen,
        });
    }
    idle_turn_summary(transcript)
}

fn pending_permission_summary(transcript: &Transcript) -> Option<String> {
    let permission = transcript.permissions.first()?;
    if let Some(question) = &permission.question {
        if let Some(text) = clean_line(&question.text, MAX_ACTIVITY) {
            return Some(text);
        }
        if let Some(header) = question
            .header
            .as_deref()
            .and_then(|header| clean_line(header, MAX_ACTIVITY))
        {
            return Some(header);
        }
    }
    if let Some(title) = clean_line(&permission.title, MAX_ACTIVITY) {
        return Some(title);
    }
    if let Some(guest) = &permission.guest
        && let Some(name) = clean_line(&guest.guest.name, MAX_ACTIVITY)
    {
        return Some(name);
    }
    Some(fl!("chat-needs-input"))
}

fn running_tool_summary(transcript: &Transcript) -> Option<String> {
    let (mut steps, subagents): (Vec<&Tool>, Vec<&Tool>) = transcript
        .entries
        .iter()
        .rev()
        .take(128)
        .take_while(|entry| !matches!(entry.kind, EntryKind::User { .. } | EntryKind::Turn(_)))
        .filter_map(|entry| match &entry.kind {
            EntryKind::Tool(tool)
                if !tool.has_private_command_text()
                    && matches!(tool.status, ToolStatus::Pending | ToolStatus::InProgress) =>
            {
                Some(tool)
            }
            _ => None,
        })
        .partition(|tool| tool.kind != ToolKind::Subagent);
    let extra = steps.len().saturating_sub(1);
    steps.extend(subagents);
    let tool = steps.first()?;
    let primary = format_tool(tool)?;
    if extra > 0 {
        let more = fl!("chat-working-more", count = extra);
        return clean_line(&format!("{primary} ({more})"), MAX_ACTIVITY);
    }
    Some(primary)
}

fn format_tool(tool: &Tool) -> Option<String> {
    if let Some(target) = tool
        .locations
        .first()
        .and_then(|path| clean_line(short_path(path), MAX_ACTIVITY))
    {
        let label = match tool.kind {
            ToolKind::Delete => Some(fl!("chat-working-deleting", target = target.as_str())),
            ToolKind::Edit => Some(fl!("chat-working-editing", target = target.as_str())),
            ToolKind::Move => Some(fl!("chat-working-moving", target = target.as_str())),
            ToolKind::Read => Some(fl!("chat-working-reading", target = target.as_str())),
            ToolKind::Search => Some(fl!("chat-working-searching", target = target.as_str())),
            _ => None,
        };
        if let Some(label) = label {
            return clean_line(&label, MAX_ACTIVITY);
        }
    }
    let first_line = tool
        .title
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let unquoted = first_line
        .strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .filter(|inner| !inner.contains('`'))
        .unwrap_or(first_line);
    clean_line(unquoted, MAX_ACTIVITY)
}

fn running_background_summary(transcript: &Transcript) -> Option<String> {
    transcript
        .activities
        .iter()
        .rev()
        .filter(|activity| activity.is_running())
        .find_map(|activity| {
            activity
                .detail
                .as_deref()
                .and_then(|detail| clean_line(detail, MAX_ACTIVITY))
                .or_else(|| clean_line(&activity.label, MAX_ACTIVITY))
        })
}

fn active_plan_step(transcript: &Transcript) -> Option<String> {
    transcript
        .plan
        .iter()
        .find(|step| step.status == PlanStatus::InProgress)
        .and_then(|step| clean_line(&step.content, MAX_ACTIVITY))
}

fn idle_turn_summary(transcript: &Transcript) -> Option<String> {
    let last_non_notice = transcript
        .entries
        .iter()
        .rev()
        .take(64)
        .find(|entry| !matches!(entry.kind, EntryKind::Notice { .. }));
    if let Some(entry) = last_non_notice
        && let EntryKind::Turn(summary) = &entry.kind
    {
        match summary.end {
            TurnEnd::Failed => return Some(fl!("chat-status-failed")),
            TurnEnd::Cancelled | TurnEnd::Limit | TurnEnd::Refused => {
                return Some(fl!("chat-activity-stopped"));
            }
            TurnEnd::Done | TurnEnd::Other => {}
        }
    }
    // Find the latest non-empty assistant reply from the most recent turn.
    for entry in transcript.entries.iter().rev().take(64) {
        match &entry.kind {
            EntryKind::User { .. } => break,
            EntryKind::Agent { text } => {
                if let Some(preview) = first_prose_line(text) {
                    return Some(preview);
                }
            }
            _ => {}
        }
    }
    None
}

fn first_prose_line(text: &str) -> Option<String> {
    let mut in_fence = false;
    for line in text.lines().take(64) {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.is_empty() {
            continue;
        }
        let stripped = trimmed
            .trim_start_matches(['#', '>', '-', '*', '•', ' '])
            .trim();
        if let Some(cleaned) = clean_line(stripped, MAX_ACTIVITY) {
            return Some(cleaned);
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
