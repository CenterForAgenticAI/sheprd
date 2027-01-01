//! Bridges live chat transcript notifications (local and remote, including PR
//! watch updates, errors, questions, `::wizz`, and finished verdicts) into
//! desktop's unified `DesktopAlerts` pipeline and OS Notification Center.
// i18n: migrated

use crate::{
    SheprdWindow,
    chat::session::notifications::Event as SessionEvent,
    config::NotificationDelivery,
    core_terminals::Host,
    i18n::fl,
    icons::AgentIcon,
    notifications::{
        desktop::{
            DelayedChatAlert, DesktopAlert, DesktopAlertKind, DesktopAlertTarget, DesktopAlerts,
            PermissionKey,
        },
        safe_text,
    },
    window::{
        main_window::MainWindow,
        system_notifications::{self, answers::Request as AnswerRequest},
    },
};
use gpui::{App, Context, Window};
use sheprd_chat_protocol::{Command, PullRequest, Status};
use sheprd_remote_control::push::Kind;
use std::time::{Duration, Instant, SystemTime};

/// One chat pane's drained notifications plus metadata captured before mutating window state.
struct DrainedChat {
    key: String,
    target: crate::chat::Target,
    agent_name: String,
    epoch: Option<uuid::Uuid>,
    events: Vec<SessionEvent>,
}

/// Stable tag for one chat pane across windows, scoped by route + pane id.
pub(crate) fn chat_tag(target: &crate::chat::Target) -> String {
    match &target.route {
        crate::chat::Route::Local => format!("chat:local:{}", target.pane_id),
        crate::chat::Route::Ssh(ssh) => format!("chat:ssh:{}:{}", ssh, target.pane_id),
        crate::chat::Route::Remote(connect) => {
            format!("chat:remote:{:?}:{}", connect, target.pane_id)
        }
    }
}

/// Splits a PR-watch digest body (`#908 · New comment from Greptile\n...` or
/// `✅ ...\n...` / `❌ ...\n...`) into `(digest_line, remaining_body)`.
pub(crate) fn split_pr_digest(body: &str) -> (Option<String>, Option<String>) {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    let mut lines = trimmed.lines();
    let first = lines.next().unwrap_or_default().trim();
    let rest: String = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
    let looks_like_digest =
        first.starts_with('#') || first.starts_with('\u{2705}') || first.starts_with('\u{274c}');
    if looks_like_digest {
        (Some(first.to_owned()), (!rest.is_empty()).then_some(rest))
    } else {
        (None, Some(trimmed.to_owned()))
    }
}

/// Extracts a short `#123` tag from a PR digest or URL for the card pill.
fn pr_pill(digest: Option<&str>, pr_url: Option<&str>) -> Option<String> {
    if let Some(digest) = digest
        && let Some(rest) = digest.strip_prefix('#')
    {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return Some(format!("#{digits}"));
        }
    }
    if let Some(url) = pr_url
        && let Some(pr) = PullRequest::parse(url)
    {
        return Some(format!("#{}", pr.number));
    }
    None
}

impl SheprdWindow {
    /// Refreshes `(pane_id, title, workspace)` context on each live chat
    /// session before polling incoming frames, so `Session::apply` builds
    /// accurate titles matching mobile push.
    pub(crate) fn sync_chat_notify_contexts(&mut self, cx: &App) {
        let keys: Vec<(String, crate::chat::Target)> = self
            .chats
            .all_panes()
            .map(|pane| (pane.target.pane_id.clone(), pane.target.clone()))
            .collect();
        let contexts: Vec<(String, String, String)> = keys
            .into_iter()
            .map(|(key, target)| {
                let (title, workspace) = self.chat_context_labels(&key, &target, cx);
                (key, title, workspace)
            })
            .collect();
        for (key, title, workspace) in contexts {
            if let Some(pane) = self.chats.pane_mut(&key) {
                pane.session.set_notify_context(key, title, workspace);
            }
        }
    }

    /// Resolves `(task_title, workspace_label)` for any chat pane (local or
    /// remote, Herdr 1 or Herdr 2).
    fn chat_context_labels(
        &self,
        key: &str,
        target: &crate::chat::Target,
        cx: &App,
    ) -> (String, String) {
        if let Some((host, terminal)) = crate::chat::core_pane::parse_key(key) {
            let info = self.core_terminals.reported(&host, &terminal);
            let title = info.and_then(|i| i.title.clone()).unwrap_or_default();
            let workspace = self
                .core_terminals
                .chat_tab_on(&host, &terminal)
                .and_then(|tab| cx.try_global::<crate::browser::Store>()?.get(tab))
                .and_then(|shown| {
                    self.endpoint_index_for_host(&host)
                        .map(|idx| self.sessions(idx))
                        .and_then(|sessions| {
                            sessions
                                .workspace(&shown.workspace_id)
                                .map(|ws| ws.label.clone())
                        })
                })
                .unwrap_or_default();
            return (title, workspace);
        }
        // Herdr 1 chat pane: find workspace & title from its endpoint's snapshot.
        let endpoint_idx = self.endpoint_index_for_route(&target.route);
        let snapshot = endpoint_idx.and_then(|idx| {
            if idx == self.selected_endpoint {
                self.live.snapshot.as_deref()
            } else {
                self.endpoints.get(idx)?.live.snapshot.as_deref()
            }
        });
        let Some(snapshot) = snapshot else {
            return (String::new(), String::new());
        };
        let pane = snapshot.panes.iter().find(|p| p.pane_id == target.pane_id);
        let agent = snapshot.agents.iter().find(|a| a.pane_id == target.pane_id);
        let workspace = pane
            .and_then(|pane| {
                snapshot
                    .workspaces
                    .iter()
                    .find(|w| w.workspace_id == pane.workspace_id)
            })
            .map(|ws| ws.label.clone())
            .unwrap_or_default();
        let title = agent
            .and_then(|a| {
                a.title
                    .clone()
                    .or_else(|| a.terminal_title_stripped.clone())
            })
            .or_else(|| {
                pane.and_then(|pane| {
                    snapshot
                        .tabs
                        .iter()
                        .find(|t| t.tab_id == pane.tab_id)
                        .map(|t| t.label.clone())
                })
            })
            .unwrap_or_default();
        (title, workspace)
    }

    pub(crate) fn endpoint_index_for_host(&self, host: &Host) -> Option<usize> {
        match host {
            Host::Local => self
                .endpoints
                .iter()
                .position(|e| !e.connection.target.is_remote()),
            Host::Remote(scope) => self.endpoints.iter().position(|e| e.id == scope.as_str()),
        }
    }

    pub(crate) fn endpoint_index_for_route(&self, route: &crate::chat::Route) -> Option<usize> {
        match route {
            crate::chat::Route::Local => self
                .endpoints
                .iter()
                .position(|e| !e.connection.target.is_remote()),
            crate::chat::Route::Ssh(ssh) => self.endpoints.iter().position(|e| {
                matches!(&e.connection.target, sheprd_client::ConnectTarget::Ssh { target, .. } if target == ssh)
            }),
            crate::chat::Route::Remote(connect) => self
                .endpoints
                .iter()
                .position(|e| e.connection.target == *connect),
        }
    }

    pub(crate) fn host_label_for_route(&self, route: &crate::chat::Route) -> Option<String> {
        let multi = self.endpoints.len() > 1;
        let idx = self.endpoint_index_for_route(route)?;
        let ep = self.endpoints.get(idx)?;
        if multi || ep.connection.target.is_remote() {
            Some(safe_text(&ep.label, 48))
        } else {
            None
        }
    }

    pub(crate) fn host_label_for_host(&self, host: &Host) -> Option<String> {
        let multi = self.endpoints.len() > 1;
        match host {
            Host::Local => {
                if !multi {
                    return None;
                }
                self.endpoint_index_for_host(host)
                    .and_then(|i| self.endpoints.get(i))
                    .map(|e| safe_text(&e.label, 48))
                    .or_else(|| Some(fl!("notifications-host-local")))
            }
            Host::Remote(scope) => self
                .endpoint_index_for_host(host)
                .and_then(|i| self.endpoints.get(i))
                .map(|e| safe_text(&e.label, 48))
                .or_else(|| Some(safe_text(scope.as_str(), 48))),
        }
    }

    /// Whether `(host, terminal)` currently has a live attached chat stream,
    /// so plain-terminal status polling avoids emitting a duplicate banner.
    pub(crate) fn has_live_chat_for(
        &self,
        host: &Host,
        terminal: &sheprd_backend::TerminalId,
    ) -> bool {
        let key = crate::chat::core_pane::key_on(host, terminal);
        self.chats
            .pane(&key)
            .is_some_and(|pane| pane.session.live())
    }

    /// Whether `key` is actively visible and focused on screen in this window.
    fn chat_is_in_front(&self, key: &str, window: &Window, cx: &App) -> bool {
        if !window.is_window_active() {
            return false;
        }
        let on_screen = self.on_screen_chat_panes(cx);
        if !on_screen.iter().any(|pane| pane == key) {
            return false;
        }
        let focused = self
            .focused_core_key(window, cx)
            .or_else(|| self.live.snapshot.as_ref()?.focused_pane_id.clone());
        focused.as_deref() == Some(key)
    }

    /// Drains live chat notification decisions across every local and remote
    /// chat pane, holds ordinary alerts for `delay_seconds`, and flushes due
    /// alerts through the unified desktop alert pipeline.
    pub(crate) fn process_chat_notifications(&mut self, window: &Window, cx: &mut Context<Self>) {
        let shortcuts = crate::text_shortcuts::Store::current(cx);
        let mut drained: Vec<DrainedChat> = Vec::new();
        for pane in self.chats.all_panes_mut() {
            let events = pane.session.take_notifications();
            if events.is_empty() {
                continue;
            }
            drained.push(DrainedChat {
                key: pane.target.pane_id.clone(),
                target: pane.target.clone(),
                agent_name: pane.session.agent().to_owned(),
                epoch: pane.session.since().map(|c| c.epoch),
                events,
            });
        }
        let now = Instant::now();
        let delay = Duration::from_secs(self.config.notifications.delay_seconds);
        for item in drained {
            let DrainedChat {
                key,
                target,
                agent_name,
                epoch,
                events,
            } = item;
            let tag = chat_tag(&target);
            let silenced = self.chat_is_silenced(&key, &target, cx);
            let in_front = self.chat_is_in_front(&key, window, cx);
            let host_label = self.host_label_for_route(&target.route);
            let agent_icon = {
                let icon = AgentIcon::from_identity(Some(&agent_name.to_ascii_lowercase()));
                (icon != AgentIcon::Generic).then_some(icon)
            };
            for event in events {
                let note = match event {
                    SessionEvent::ClearPermission { epoch, permission } => {
                        self.dismiss_desktop_alert_permission(&tag, (epoch, permission), cx);
                        continue;
                    }
                    SessionEvent::Notify(note) => *note,
                };
                if silenced {
                    continue;
                }
                let note = note.with_shortcuts(&shortcuts);
                let (digest_line, body) = if note.kind == Kind::TurnEnded {
                    split_pr_digest(&note.body)
                } else {
                    (
                        None,
                        (!note.body.trim().is_empty()).then_some(note.body.clone()),
                    )
                };
                let is_pr_watch = digest_line.is_some();
                // Respect `finished = false` for ordinary TurnEnded notices,
                // while keeping `::wizz`, questions, errors, and PR updates.
                if note.kind == Kind::TurnEnded
                    && !note.wizz
                    && !is_pr_watch
                    && !self.config.notifications.finished
                {
                    continue;
                }
                // Suppress when the user is actively looking at this exact
                // visible chat, unless the agent explicitly called `::wizz`.
                if in_front && !note.wizz {
                    continue;
                }
                let kind = match note.kind {
                    Kind::Question | Kind::Signature => DesktopAlertKind::Question,
                    Kind::Error => DesktopAlertKind::Error,
                    Kind::PrReady => DesktopAlertKind::PrReady,
                    Kind::TurnEnded if is_pr_watch => DesktopAlertKind::PrWatch,
                    _ => DesktopAlertKind::Finished,
                };
                let category_pill = match kind {
                    DesktopAlertKind::Question => Some(
                        if note
                            .permission
                            .as_ref()
                            .is_some_and(|p| p.question.is_some())
                        {
                            fl!("notifications-category-question")
                        } else {
                            fl!("notifications-category-approval")
                        },
                    ),
                    DesktopAlertKind::Error => Some(fl!("notifications-category-error")),
                    DesktopAlertKind::PrWatch => {
                        pr_pill(digest_line.as_deref(), note.pr.as_deref())
                            .or_else(|| Some(fl!("notifications-category-pr-watch")))
                    }
                    DesktopAlertKind::PrReady => Some(fl!("notifications-category-pr-ready")),
                    _ => pr_pill(None, note.pr.as_deref()),
                };
                // Build approval buttons strictly for the exact permission this
                // notification describes (never an unrelated earlier permission).
                let permission_id = note.permission.as_ref().map(|p| p.id);
                let permission_key = epoch.zip(permission_id);
                let request = if kind == DesktopAlertKind::Question {
                    note.permission.as_ref().and_then(|permission| {
                        let pane = self.chats.pane(&key)?;
                        AnswerRequest::for_permission(
                            &key,
                            &target,
                            epoch,
                            pane.session.transcript(),
                            permission,
                        )
                    })
                } else {
                    None
                };
                let next_step = note.next.first().cloned();
                let id = cx.default_global::<DesktopAlerts>().alloc_id();
                let digest_line = digest_line
                    .map(|d| safe_text(&d, 160))
                    .filter(|d| !d.trim().is_empty());
                let body = body
                    .map(|b| safe_text(&b, 360))
                    .filter(|b| !b.trim().is_empty());
                let alert = DesktopAlert {
                    id,
                    tag: tag.clone(),
                    kind,
                    host_label: host_label.clone(),
                    category_pill,
                    agent: agent_icon,
                    title: safe_text(&note.title, 140),
                    digest_line,
                    body,
                    wizz: note.wizz,
                    target: DesktopAlertTarget::Chat {
                        chat_key: key.clone(),
                        target: Box::new(target.clone()),
                    },
                    request,
                    permission_key,
                    pr_url: note.pr.clone(),
                    next_step,
                    at: SystemTime::now(),
                    expires_at: now + kind.lifetime(),
                    paused_remaining: None,
                };
                if delay > Duration::ZERO && !note.wizz {
                    cx.default_global::<DesktopAlerts>()
                        .delay_chat(DelayedChatAlert {
                            window_id: window.window_handle().window_id(),
                            ready_at: now + delay,
                            alert,
                            chat_key: key.clone(),
                            target: Box::new(target.clone()),
                            permission_id,
                        });
                } else {
                    self.dispatch_desktop_alert(alert, window, cx);
                }
            }
        }
        self.flush_delayed_chat_notifications(now, window, cx);
    }

    /// Dispatches any delayed chat alerts owned by this window whose
    /// `delay_seconds` elapsed, re-checking mutes, on-screen focus, pending
    /// permission, and turn state.
    fn flush_delayed_chat_notifications(
        &mut self,
        now: Instant,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let window_id = window.window_handle().window_id();
        let open: std::collections::HashSet<gpui::WindowId> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        let due = if cx.has_global::<DesktopAlerts>() {
            cx.global_mut::<DesktopAlerts>()
                .take_due_chat(window_id, now, |id| open.contains(&id))
        } else {
            return;
        };
        for item in due {
            let Some(pane) = self.chats.pane(&item.chat_key) else {
                continue;
            };
            if pane.target != *item.target {
                continue;
            }
            let transcript = pane.session.transcript();
            if let Some(perm_id) = item.permission_id
                && !transcript.permissions.iter().any(|p| p.id == perm_id)
            {
                continue;
            }
            if matches!(
                item.alert.kind,
                DesktopAlertKind::Finished | DesktopAlertKind::PrWatch
            ) && transcript.status == Status::Working
            {
                continue;
            }
            if self.chat_is_silenced(&item.chat_key, &item.target, cx) {
                continue;
            }
            if self.chat_is_in_front(&item.chat_key, window, cx) && !item.alert.wizz {
                continue;
            }
            self.dispatch_desktop_alert(item.alert, window, cx);
        }
    }

    fn chat_is_silenced(&self, key: &str, target: &crate::chat::Target, cx: &App) -> bool {
        if let Some((host, terminal)) = crate::chat::core_pane::parse_key(key) {
            return self.core_terminal_silenced(&host, &terminal, cx);
        }
        let Some(idx) = self.endpoint_index_for_route(&target.route) else {
            return false;
        };
        let endpoint = &self.endpoints[idx];
        let snapshot = if idx == self.selected_endpoint {
            self.live.snapshot.as_deref()
        } else {
            endpoint.live.snapshot.as_deref()
        };
        let Some(snapshot) = snapshot else {
            return false;
        };
        let silenced = crate::notification_mutes::Mutes::silenced_in(cx, endpoint, snapshot);
        silenced.host() || silenced.pane(&target.pane_id)
    }

    /// Unified dispatcher for every `DesktopAlert`:
    /// - Always records in unified Notification History (`Overview > Recent alerts`).
    /// - Respects quiet hours for presentation (history still keeps it).
    /// - Delivers to OS Notification Center when `Delivery::System`.
    /// - Pushes to the redesigned in-app Sheprd stack when `Delivery::App`.
    pub(crate) fn dispatch_desktop_alert(
        &mut self,
        alert: DesktopAlert,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let fallback_host = fl!("notifications-host-local");
        cx.default_global::<DesktopAlerts>()
            .record_history(&alert, &fallback_host);
        if self.config.notifications.quiet() {
            cx.notify();
            return;
        }
        match self.config.notifications.delivery() {
            NotificationDelivery::Off => {}
            NotificationDelivery::App => {
                let now = Instant::now();
                cx.default_global::<DesktopAlerts>().push_active(alert, now);
                cx.notify();
            }
            NotificationDelivery::System => {
                if let Some(handle) = MainWindow::of(window, cx) {
                    system_notifications::post_desktop_alert(handle, alert, cx);
                }
            }
        }
    }

    /// Removes a permission notification by `(tag, epoch, permission)` from
    /// both the in-app stack / delayed queue and the OS notification center,
    /// leaving any newer approval for the same chat untouched.
    pub(crate) fn dismiss_desktop_alert_permission(
        &mut self,
        tag: &str,
        key: PermissionKey,
        cx: &mut Context<Self>,
    ) {
        let removed = cx.try_global::<DesktopAlerts>().is_some()
            && cx
                .global_mut::<DesktopAlerts>()
                .dismiss_permission(tag, key);
        system_notifications::dismiss_permission(tag, key, cx);
        if removed {
            cx.notify();
        }
    }

    /// Navigates to the origin of a `DesktopAlertTarget` (local or remote chat,
    /// local or remote plain terminal, PR URL/workspace, or Automations).
    pub(crate) fn open_desktop_alert_target(
        &mut self,
        target: &DesktopAlertTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        if self.menu.page.is_some() {
            return;
        }
        match target {
            DesktopAlertTarget::Chat { chat_key, target } => {
                if let Some((host, terminal)) = crate::chat::core_pane::parse_key(chat_key) {
                    self.open_host_core_terminal(&host, &terminal, window, cx);
                } else if let Some(idx) = self.endpoint_index_for_route(&target.route) {
                    let endpoint_id = self.endpoints[idx].id.clone();
                    self.navigate_endpoint(
                        &endpoint_id,
                        crate::NavigationTarget::Pane(target.pane_id.as_str()),
                        cx,
                    );
                }
            }
            DesktopAlertTarget::CoreTerminal { host, terminal } => {
                self.open_host_core_terminal(host, terminal, window, cx);
            }
            DesktopAlertTarget::PullRequest {
                url,
                endpoint_id,
                workspace_id,
            } => {
                if let (Some(endpoint), Some(workspace)) = (endpoint_id, workspace_id) {
                    self.navigate_endpoint(
                        endpoint,
                        crate::NavigationTarget::Workspace(workspace.as_str()),
                        cx,
                    );
                }
                cx.open_url(url);
            }
            DesktopAlertTarget::Automation { .. } => {
                self.show_activity_panel(crate::sidebar::ActivityPanel::Automations, window, cx);
            }
        }
        cx.notify();
    }

    /// Opens a `herdr-core` terminal on either `Host::Local` or `Host::Remote`.
    pub(crate) fn open_host_core_terminal(
        &mut self,
        host: &Host,
        terminal: &sheprd_backend::TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.core_terminals.chat_tab_on(host, terminal) {
            let workspace = cx
                .try_global::<crate::browser::Store>()
                .and_then(|store| store.get(tab))
                .map(|shown| shown.workspace_id.clone());
            if let Some(workspace) = workspace
                && let Some(idx) = self.endpoint_index_for_host(host)
            {
                let endpoint = self.endpoints[idx].id.clone();
                self.navigate_endpoint(
                    &endpoint,
                    crate::NavigationTarget::Workspace(workspace.as_str()),
                    cx,
                );
            }
            self.show_core_pane(tab, terminal, window, cx);
        } else if *host == Host::Local
            && let Some(view) = self.core_fallback_view()
        {
            window.focus(&view.read(cx).focus_handle().clone(), cx);
        }
    }

    /// Sends a `::next` suggestion straight from an in-app notification card.
    pub(crate) fn send_next_from_alert(
        &mut self,
        target: &DesktopAlertTarget,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let DesktopAlertTarget::Chat { chat_key, target } = target else {
            return false;
        };
        let origin = Some(target.origin(cx));
        let command = Command::Prompt {
            attachments: Vec::new(),
            origin,
            text: text.to_owned(),
        };
        match self.chat_send_checked(chat_key, target, command, cx) {
            Ok(()) => {
                cx.notify();
                true
            }
            Err(error) => {
                tracing::warn!(error = ?error, "Could not send ::next from notification");
                false
            }
        }
    }

    /// Mutes notifications for the chat/pane named by `target` (quick-mute on in-app card).
    pub(crate) fn mute_desktop_alert_target(
        &mut self,
        target: &DesktopAlertTarget,
        cx: &mut Context<Self>,
    ) {
        if let DesktopAlertTarget::Chat { chat_key, target } = target
            && let Some(pane) = self.chats.pane_mut(chat_key)
            && pane.target == **target
            && let Some(inbox) = pane.session.transcript().inbox
        {
            let _ = pane.send(Command::Inbox {
                edit: sheprd_chat_protocol::inbox::Edit {
                    session: inbox.session,
                    revision: inbox.revision,
                    action: sheprd_chat_protocol::inbox::Action::MutePush,
                    until_ms: None,
                },
            });
            cx.notify();
        }
    }
}
