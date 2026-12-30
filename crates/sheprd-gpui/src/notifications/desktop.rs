//! Unified desktop alerts shared across OS notifications (`Delivery::System`),
//! redesigned in-app Sheprd cards (`Delivery::App`), and Notification History
//! (`Overview > Recent alerts`).
//!
//! Feeds live chat transcript decisions (local and remote, including PR watch
//! updates, errors, questions, `::wizz`, and finished verdicts), PR
//! ready-to-merge transitions, local and remote plain-terminal agents, and
//! automations through one bounded app-wide store.
// i18n: migrated

use crate::{
    icons::AgentIcon,
    notifications::{HISTORY_LIMIT, safe_text},
    window::system_notifications::answers::Request as AnswerRequest,
};
use gpui::{Global, WindowId};
use sheprd_backend::TerminalId;
use sheprd_remote_control::push::ReadyPulls;
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant, SystemTime},
};

/// Maximum queued/active in-app desktop alert cards kept at once.
pub(crate) const ACTIVE_LIMIT: usize = 16;
/// Maximum simultaneously visible cards in the stacked in-app view.
pub(crate) const STACK_VISIBLE_LIMIT: usize = 3;

/// Visual and behavioral category of a desktop alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DesktopAlertKind {
    Question,
    Finished,
    PrWatch,
    PrReady,
    Error,
    Automation,
}

impl DesktopAlertKind {
    /// How long an unhovered in-app card stays visible before auto-expiring.
    pub(crate) fn lifetime(self) -> Duration {
        match self {
            Self::Question | Self::Automation => Duration::from_secs(15),
            Self::Error => Duration::from_secs(10),
            Self::Finished | Self::PrWatch | Self::PrReady => Duration::from_secs(7),
        }
    }

    pub(crate) fn is_attention(self) -> bool {
        matches!(self, Self::Question | Self::Error | Self::Automation)
    }

    pub(crate) fn icon_path(self) -> &'static str {
        match self {
            Self::Question => "icons/bell.svg",
            Self::Finished => "icons/check.svg",
            Self::PrWatch | Self::PrReady => "icons/pull-request.svg",
            Self::Error => "icons/error.svg",
            Self::Automation => "icons/automations.svg",
        }
    }
}

/// Maximum delayed chat alerts buffered awaiting `delay_seconds`.
const MAX_DELAYED_CHAT: usize = 32;

/// Exact session epoch + permission id identifying one approval/question alert.
pub(crate) type PermissionKey = (uuid::Uuid, sheprd_chat_protocol::PermissionId);

/// One chat alert held for the configured `delay_seconds` before re-checking
/// whether it still applies (still pending / not muted / not focused).
#[derive(Clone, Debug)]
pub(crate) struct DelayedChatAlert {
    pub(crate) window_id: WindowId,
    pub(crate) ready_at: Instant,
    pub(crate) alert: DesktopAlert,
    pub(crate) chat_key: String,
    pub(crate) target: Box<crate::chat::Target>,
    /// For `Question` alerts, the exact permission id that must still be pending.
    pub(crate) permission_id: Option<sheprd_chat_protocol::PermissionId>,
}

/// Where clicking a desktop alert navigates.
#[derive(Clone, Debug)]
pub(crate) enum DesktopAlertTarget {
    Chat {
        chat_key: String,
        target: Box<crate::chat::Target>,
    },
    CoreTerminal {
        host: crate::core_terminals::Host,
        terminal: TerminalId,
    },
    PullRequest {
        url: String,
        endpoint_id: Option<String>,
        workspace_id: Option<String>,
    },
    Automation {
        host: String,
    },
}

/// One rich desktop alert presented in-app, via OS Notification Center, or both.
#[derive(Clone, Debug)]
pub(crate) struct DesktopAlert {
    pub(crate) id: u64,
    /// Stable dedup / replacement / withdraw tag (e.g. `chat:...`, `pr:...`).
    pub(crate) tag: String,
    pub(crate) kind: DesktopAlertKind,
    /// Display name of the host when connected to multiple hosts or a remote host.
    pub(crate) host_label: Option<String>,
    /// Short pill label (e.g. `PR update`, `Ready to merge`, `Needs approval`, `acme/api #908`).
    pub(crate) category_pill: Option<String>,
    pub(crate) agent: Option<AgentIcon>,
    pub(crate) title: String,
    /// Highlighted top line for PR watch / CI updates (e.g. `#908 · New comment from Greptile`).
    pub(crate) digest_line: Option<String>,
    pub(crate) body: Option<String>,
    /// Agent called `::wizz` or urgent interaction block.
    pub(crate) wizz: bool,
    pub(crate) target: DesktopAlertTarget,
    /// Live permission or question request that inline / OS buttons can answer.
    pub(crate) request: Option<AnswerRequest>,
    /// Exact `(epoch, permission_id)` for permission/question alerts (even when
    /// no answer buttons are offered), so a replayed resolution only dismisses
    /// its matching request.
    pub(crate) permission_key: Option<PermissionKey>,
    /// Pull request URL associated with this alert (for Open PR action).
    pub(crate) pr_url: Option<String>,
    /// Primary `::next` quick-send message resolved against text shortcuts (in-app cards).
    pub(crate) next_step: Option<String>,
    pub(crate) at: SystemTime,
    pub(crate) expires_at: Instant,
    /// Remaining lifetime frozen while the user hovers over this card.
    pub(crate) paused_remaining: Option<Duration>,
}

impl DesktopAlert {
    /// Combined plain body for OS notification banners (digest line + body + host).
    pub(crate) fn os_body(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        if let Some(digest) = self.digest_line.as_deref() {
            let cleaned = safe_text(digest, 160);
            if !cleaned.trim().is_empty() {
                lines.push(cleaned);
            }
        }
        if let Some(body) = self.body.as_deref() {
            let cleaned = safe_text(body, 360);
            if !cleaned.trim().is_empty() {
                lines.push(cleaned);
            }
        }
        if lines.is_empty()
            && let Some(pill) = self.category_pill.as_deref()
        {
            let cleaned = safe_text(pill, 80);
            if !cleaned.trim().is_empty() {
                lines.push(cleaned);
            }
        }
        lines.join("\n")
    }

    /// Title shown on OS notification banners (prefixes host label when multi-host).
    pub(crate) fn os_title(&self) -> String {
        match self.host_label.as_deref().filter(|s| !s.is_empty()) {
            Some(host) if !self.title.starts_with(host) => {
                safe_text(&format!("{host} · {}", self.title), 120)
            }
            _ => safe_text(&self.title, 120),
        }
    }
}

/// Entry persisted in the app-wide Notification History (`Overview > Recent alerts`).
#[derive(Clone, Debug)]
pub(crate) struct DesktopHistoryEntry {
    pub(crate) id: u64,
    pub(crate) at: SystemTime,
    pub(crate) host_label: String,
    pub(crate) kind: DesktopAlertKind,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) target: DesktopAlertTarget,
    pub(crate) pane_label: Option<String>,
}

/// App-wide global holding active in-app desktop cards, unified history,
/// per-host `ReadyPulls` trackers, and remote-host plain-terminal attention.
#[derive(Default)]
pub(crate) struct DesktopAlerts {
    active: VecDeque<DesktopAlert>,
    history: VecDeque<DesktopHistoryEntry>,
    delayed_chat: VecDeque<DelayedChatAlert>,
    hovered: Option<u64>,
    next_id: u64,
    revision: u64,
    pub(crate) ready_pulls: HashMap<String, ReadyPulls>,
    pub(crate) pr_checked: Option<Instant>,
    pub(crate) remote_heard: HashMap<crate::core_terminals::Host, sheprd_notify::Heard<WindowId>>,
}

impl Global for DesktopAlerts {}

impl DesktopAlerts {
    /// Allocates a strictly unique nonzero alert ID (1, 2, 3, ...).
    pub(crate) fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.next_id
    }

    /// Buffers a chat alert until `ready_at`, replacing any older delayed
    /// alert with the same tag.
    pub(crate) fn delay_chat(&mut self, delayed: DelayedChatAlert) {
        self.delayed_chat
            .retain(|old| old.alert.tag != delayed.alert.tag);
        if self.delayed_chat.len() >= MAX_DELAYED_CHAT {
            self.delayed_chat.pop_front();
        }
        self.delayed_chat.push_back(delayed);
    }

    /// Removes and returns delayed chat alerts belonging to `window_id` whose
    /// `ready_at <= now`, and prunes alerts whose owning window is no longer
    /// open so another window never consumes or checks the wrong chat.
    pub(crate) fn take_due_chat(
        &mut self,
        window_id: WindowId,
        now: Instant,
        is_open: impl Fn(WindowId) -> bool,
    ) -> Vec<DelayedChatAlert> {
        let mut due = Vec::new();
        let mut remaining = VecDeque::with_capacity(self.delayed_chat.len());
        while let Some(item) = self.delayed_chat.pop_front() {
            if !is_open(item.window_id) {
                continue;
            }
            if item.window_id == window_id && item.ready_at <= now {
                due.push(item);
            } else {
                remaining.push_back(item);
            }
        }
        self.delayed_chat = remaining;
        due
    }

    /// Shows `alert` in the in-app stack, replacing any existing card with the
    /// same `tag` in place so repeated updates for one chat stay tidy.
    pub(crate) fn push_active(&mut self, mut alert: DesktopAlert, now: Instant) {
        if alert.id == 0 {
            alert.id = self.alloc_id();
        }
        alert.expires_at = now + alert.kind.lifetime();
        alert.paused_remaining = None;
        if let Some(existing) = self.active.iter_mut().find(|a| a.tag == alert.tag) {
            if self.hovered == Some(existing.id) {
                self.hovered = Some(alert.id);
                alert.paused_remaining = Some(alert.kind.lifetime());
            }
            *existing = alert;
            self.revision = self.revision.saturating_add(1);
            return;
        }
        if self.active.len() >= ACTIVE_LIMIT {
            let dropped = self.active.pop_front();
            if dropped.is_some_and(|d| self.hovered == Some(d.id)) {
                self.hovered = None;
            }
        }
        self.active.push_back(alert);
        self.revision = self.revision.saturating_add(1);
    }

    /// Records `alert` into the unified Notification History shelf.
    pub(crate) fn record_history(&mut self, alert: &DesktopAlert, fallback_host: &str) {
        let detail = alert
            .digest_line
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| alert.body.as_deref().and_then(|b| b.lines().next()))
            .or(alert.category_pill.as_deref())
            .unwrap_or_default()
            .to_owned();
        let pane_label = match &alert.target {
            DesktopAlertTarget::Chat { chat_key, .. } => Some(chat_key.clone()),
            DesktopAlertTarget::CoreTerminal { terminal, .. } => Some(terminal.to_string()),
            DesktopAlertTarget::PullRequest { url, .. } => Some(url.clone()),
            DesktopAlertTarget::Automation { host } => Some(host.clone()),
        };
        let entry = DesktopHistoryEntry {
            id: self.alloc_id(),
            at: alert.at,
            host_label: alert
                .host_label
                .clone()
                .unwrap_or_else(|| fallback_host.to_owned()),
            kind: alert.kind,
            title: alert.title.clone(),
            detail,
            target: alert.target.clone(),
            pane_label,
        };
        if self.history.len() >= HISTORY_LIMIT {
            self.history.pop_front();
        }
        self.history.push_back(entry);
        self.revision = self.revision.saturating_add(1);
    }

    pub(crate) fn dismiss_id(&mut self, id: u64) -> bool {
        let before = self.active.len();
        self.active.retain(|alert| alert.id != id);
        if self.hovered == Some(id) {
            self.hovered = None;
        }
        let removed = self.active.len() != before;
        if removed {
            self.revision = self.revision.saturating_add(1);
        }
        removed
    }

    /// Dismisses only the active card or delayed alert for `tag` whose
    /// `permission_key` matches `(epoch, permission)`.
    pub(crate) fn dismiss_permission(&mut self, tag: &str, key: PermissionKey) -> bool {
        let before_active = self.active.len();
        let hovered = self.hovered;
        self.active.retain(|alert| {
            let matches = alert.tag == tag && alert.permission_key == Some(key);
            if matches && hovered == Some(alert.id) {
                self.hovered = None;
            }
            !matches
        });
        let before_delayed = self.delayed_chat.len();
        self.delayed_chat
            .retain(|item| !(item.alert.tag == tag && item.alert.permission_key == Some(key)));
        let removed =
            self.active.len() != before_active || self.delayed_chat.len() != before_delayed;
        if removed {
            self.revision = self.revision.saturating_add(1);
        }
        removed
    }

    #[cfg(test)]
    pub(crate) fn dismiss_tag(&mut self, tag: &str) -> bool {
        let before_active = self.active.len();
        let hovered = self.hovered;
        self.active.retain(|alert| {
            let keep = alert.tag != tag;
            if !keep && hovered == Some(alert.id) {
                self.hovered = None;
            }
            keep
        });
        let before_delayed = self.delayed_chat.len();
        self.delayed_chat.retain(|item| item.alert.tag != tag);
        let removed =
            self.active.len() != before_active || self.delayed_chat.len() != before_delayed;
        if removed {
            self.revision = self.revision.saturating_add(1);
        }
        removed
    }

    pub(crate) fn clear_all(&mut self) {
        // Always drop pending remote-host posts even when no active cards,
        // history entries, or delayed chat alerts exist yet.
        for heard in self.remote_heard.values_mut() {
            heard.forget_posts();
        }
        if self.active.is_empty() && self.history.is_empty() && self.delayed_chat.is_empty() {
            return;
        }
        self.active.clear();
        self.history.clear();
        self.delayed_chat.clear();
        self.hovered = None;
        self.revision = self.revision.saturating_add(1);
    }

    /// Freezes expiry on `id` while hovered, and resumes any previously hovered card.
    pub(crate) fn set_hovered(&mut self, id: Option<u64>, now: Instant) {
        if self.hovered == id {
            return;
        }
        if let Some(prev) = self.hovered
            && let Some(alert) = self.active.iter_mut().find(|a| a.id == prev)
            && let Some(rem) = alert.paused_remaining.take()
        {
            alert.expires_at = now + rem;
        }
        self.hovered = id;
        if let Some(next) = id
            && let Some(alert) = self.active.iter_mut().find(|a| a.id == next)
        {
            alert.paused_remaining = Some(alert.expires_at.saturating_duration_since(now));
        }
    }

    /// Drops expired cards that are not currently hovered.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        let hovered = self.hovered;
        let before = self.active.len();
        self.active
            .retain(|alert| hovered == Some(alert.id) || alert.expires_at > now);
        let changed = self.active.len() != before;
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        changed
    }

    /// Up to `limit` newest active cards (newest first), plus how many more wait behind them.
    pub(crate) fn visible_stack(&self, limit: usize) -> (Vec<DesktopAlert>, usize) {
        let limit = limit.clamp(1, STACK_VISIBLE_LIMIT);
        let total = self.active.len();
        let shown: Vec<DesktopAlert> = self.active.iter().rev().take(limit).cloned().collect();
        let overflow = total.saturating_sub(shown.len());
        (shown, overflow)
    }

    pub(crate) fn active_len(&self) -> usize {
        self.active.len()
    }

    pub(crate) fn history(&self) -> impl Iterator<Item = &DesktopHistoryEntry> {
        self.history.iter()
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
