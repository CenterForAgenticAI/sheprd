//! Herdr 2 agents asking for the user. herdr-core sends no notifications, only
//! each program's status, so the app hears the changes itself: an agent that
//! becomes blocked plays the request sound, one whose turn ends plays the done
//! sound, and either counts on the Dock or taskbar badge and posts a system
//! notification when notices go to the OS. Herdr 1 decides this
//! in its daemon; the sound settings, their delay, the rule that a finished
//! turn in the tab in front stays quiet, and notification mutes
//! (`mutes.rs`) are the same.

use crate::SheprdWindow;
use gpui::{prelude::*, *};
use sheprd_backend::{AgentStatus, TerminalId, TerminalInfo};
use sheprd_client::herdr::AgentKind;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

pub(crate) use sheprd_notify::News;

/// What each herdr-core agent last reported, and the changes waiting out the
/// delay, app-wide (`sheprd_notify::Heard`). Every window lists this
/// computer's core on its own, so a change is news once, in whichever window
/// hears it first, and any window still connected plays it.
#[derive(Default)]
pub(crate) struct Heard(sheprd_notify::Heard<WindowId>);

impl Global for Heard {}

impl std::ops::Deref for Heard {
    type Target = sheprd_notify::Heard<WindowId>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Heard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Drops the Herdr 2 notifications not yet posted, as Clear All
/// Notifications does, so none arrives after it.
pub(crate) fn forget_pending_posts(cx: &mut App) {
    if cx.has_global::<Heard>() {
        cx.global_mut::<Heard>().forget_posts();
    }
}

/// The terminals in front of the user in a window: none unless it is the
/// active one, connected; else the panes of the herdr-core tab its active
/// group shows (`page`), or the stand-in shell when that group shows the
/// terminal (`fallback`). A browser or code page in front hides both.
fn in_front(
    active: bool,
    page: Option<HashSet<TerminalId>>,
    fallback: Option<TerminalId>,
) -> HashSet<TerminalId> {
    if !active {
        return HashSet::new();
    }
    page.unwrap_or_else(|| fallback.into_iter().collect())
}

impl SheprdWindow {
    /// This computer's terminals the window shows, with what the core last
    /// said of each: its local tabs' panes, and the shell shown in place of
    /// Herdr 1's terminal when it is not installed.
    fn agent_terminals<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = &'a TerminalInfo> {
        let fallback = self
            .core_fallback_view()
            .and_then(|view| self.core_terminals.infos.get(view.read(cx).terminal()));
        self.core_terminals.chat_terminals().chain(fallback)
    }

    /// Hears what changed in the latest list of the window's terminals.
    /// Call when the list changed.
    pub(super) fn hear_core_agents(&mut self, cx: &mut Context<Self>) {
        // Always hear remote hosts even if the local core has not reported yet.
        self.hear_remote_core_agents(cx);
        let Some(read) = self.core_terminals.infos.read_at() else {
            return;
        };
        let listed: Vec<(TerminalId, AgentStatus, Option<AgentKind>)> = self
            .agent_terminals(cx)
            .map(|info| {
                (
                    info.id.clone(),
                    info.agent,
                    sheprd_core_client::agent_kind(info),
                )
            })
            .collect();
        let infos = &self.core_terminals.infos;
        let heard = cx.default_global::<Heard>();
        let news = heard.hear(
            read,
            listed.iter().map(|(id, status, kind)| (id, *status, *kind)),
            |terminal| infos.get(terminal).is_some(),
        );
        // News of a muted tab's agent is dropped, so unmuting before its
        // delay ends replays nothing.
        let heard_news: Vec<(TerminalId, News)> = news
            .into_iter()
            .filter(|(terminal, _)| !self.core_terminal_silenced(&super::Host::Local, terminal, cx))
            .collect();
        let heard = cx.default_global::<Heard>();
        let now = Instant::now();
        for (terminal, news) in heard_news {
            heard.push(now, terminal, news);
        }
        // Heard its agents: the daemon leaves posting to the app now.
        crate::window::system_notifications::hold_posting(cx);
        // A click on the daemon's notification may wait for this list.
        cx.defer(crate::window::system_notifications::open_waiting_click);
    }

    /// Hears status transitions for agents in remote hosts' `herdr-core` tabs.
    fn hear_remote_core_agents(&mut self, cx: &mut Context<Self>) {
        let mut by_host: std::collections::HashMap<
            super::Host,
            Vec<(TerminalId, AgentStatus, Option<AgentKind>)>,
        > = std::collections::HashMap::new();
        for (host, info) in self.core_terminals.routed_chat_terminals() {
            if matches!(host, super::Host::Local) {
                continue;
            }
            by_host.entry(host.clone()).or_default().push((
                info.id.clone(),
                info.agent,
                sheprd_core_client::agent_kind(info),
            ));
        }
        let now = Instant::now();
        for (host, listed) in by_host {
            let Some(infos) = self.core_terminals.infos_of(&host) else {
                continue;
            };
            let Some(read) = infos.read_at() else {
                continue;
            };
            let news = {
                let store = cx.default_global::<crate::notifications::desktop::DesktopAlerts>();
                let heard = store.remote_heard.entry(host.clone()).or_default();
                heard.hear(
                    read,
                    listed.iter().map(|(id, status, kind)| (id, *status, *kind)),
                    |terminal| infos.get(terminal).is_some(),
                )
            };
            let heard_news: Vec<(TerminalId, News)> = news
                .into_iter()
                .filter(|(terminal, _)| !self.core_terminal_silenced(&host, terminal, cx))
                .collect();
            if heard_news.is_empty() {
                continue;
            }
            let store = cx.default_global::<crate::notifications::desktop::DesktopAlerts>();
            let heard = store.remote_heard.entry(host).or_default();
            for (terminal, news) in heard_news {
                heard.push(now, terminal, news);
            }
        }
    }

    /// Counts on the badge the window's herdr-core agents that need the
    /// user, as a Herdr 1 agent is counted: blocked, or done, and not muted.
    /// One the Overview lists is left out while the user's mark holds its
    /// row; the stand-in shell's, which it does not list, never is. A window
    /// that lost the core counts none.
    #[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
    pub(crate) fn count_core_agents(&self, window: WindowId, connected: bool, cx: &mut App) {
        let agents = self
            .agent_terminals(cx)
            .filter(|info| {
                if info.id.is_tmux() {
                    self.core_terminals.infos.tmux_available()
                } else {
                    connected
                }
            })
            .filter(|info| matches!(info.agent, AgentStatus::Blocked | AgentStatus::Done))
            .filter(|info| !self.core_terminal_silenced(&super::Host::Local, &info.id, cx))
            .map(|info| crate::app_badge::CoreAgent {
                terminal: info.id.clone(),
                status: info.agent,
                // The rows the Overview lists, as `core_overview_rows` finds them.
                listed: self.core_terminals.tab_of(&info.id).is_some(),
            })
            .collect();
        let infos = &self.core_terminals.infos;
        crate::app_badge::sync_core(
            window,
            agents,
            infos.lists(),
            |terminal| {
                infos
                    .get(terminal)
                    .and_then(crate::overview::core_agent_key)
            },
            cx,
        );
    }

    /// Plays the news whose delay is over and still holds, and counts the
    /// agents that need the user on the badge. Runs every tick, after
    /// `core_terminals.shown` is current. A window that lost the core
    /// counts, shows, and plays nothing, as what it last heard is stale.
    pub(super) fn tell_core_agents(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.tell_local_core_agents(window, cx);
        self.tell_remote_core_agents(window, cx);
    }

    fn tell_local_core_agents(&mut self, window: &Window, cx: &mut Context<Self>) {
        let id = window.window_handle().window_id();
        let connected = self.core_terminals.hub.backend().is_some();
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        self.count_core_agents(id, connected, cx);
        // What the active window shows: the tab of its active group, a
        // chat's included, whatever holds the keyboard, or the stand-in
        // shell while that group shows the terminal rather than a page.
        let page = self.core_terminals.shown.as_ref().map(|(tab, _)| {
            self.core_terminals
                .tabs
                .get(tab)
                .filter(|shown| shown.holds_chats() && shown.host == super::Host::Local)
                .map(|shown| shown.panes.terminals().into_iter().cloned().collect())
                .unwrap_or_default()
        });
        let terminal_shown = self.active_group().is_some_and(|group| {
            matches!(self.group_shown(group, cx), crate::browser::Shown::Terminal)
        });
        let fallback = self
            .core_fallback_view()
            .map(|view| view.read(cx).terminal().clone());
        let shown = in_front(
            window.is_window_active(),
            page,
            terminal_shown.then_some(fallback).flatten(),
        );
        let open: HashSet<WindowId> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        let heard = cx.default_global::<Heard>();
        heard.show(id, shown, |window| open.contains(&window));
        if heard.is_idle() {
            return;
        }
        // A muted tab's agent plays and posts nothing, as a muted Herdr 1
        // tab's: what waits for one muted since is dropped, not kept for an
        // unmute.
        let waiting: Vec<TerminalId> = heard.waiting().cloned().collect();
        let muted: HashSet<TerminalId> = waiting
            .into_iter()
            .filter(|terminal| {
                self.core_terminal_silenced(&super::Host::Local, terminal, cx)
                    || if terminal.is_tmux() {
                        !self.core_terminals.infos.tmux_available()
                    } else {
                        !connected
                    }
            })
            .collect();
        let heard = cx.default_global::<Heard>();
        heard.forget_due(|terminal| muted.contains(terminal));
        heard.retain_sounds(self.sound.notification_filter());
        let now = Instant::now();
        // Until the settings load, the default delay of a second.
        let delay = Duration::from_secs(self.sound.delay().unwrap_or(1));
        for (terminal, news, kind) in heard.take_due(now, delay) {
            self.sound.play_agent(
                news.sound(),
                kind.map(|kind| kind.name()),
                terminal.as_str(),
            );
        }
        // Banners wait out the notification delay the app resolved, which
        // may differ from the sound's.
        let delay = Duration::from_secs(self.config.notifications.delay_seconds);
        let posts = cx.default_global::<Heard>().take_posts(now, delay);
        if let Some(handle) = crate::window::main_window::MainWindow::of(window, cx) {
            for (terminal, news, _) in posts {
                if self.has_live_chat_for(&super::Host::Local, &terminal) {
                    continue;
                }
                if self.config.notifications.delivery()
                    == crate::config::NotificationDelivery::System
                {
                    self.post_core_notification(handle.clone(), &terminal, news, cx);
                    self.record_core_history(&super::Host::Local, &terminal, news, cx);
                } else {
                    self.post_core_desktop_alert(&super::Host::Local, &terminal, news, window, cx);
                }
            }
        }
    }

    /// Plays sound and dispatches desktop notifications for plain-terminal
    /// agents running on connected remote `herdr-core` hosts.
    fn tell_remote_core_agents(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hosts: Vec<super::Host> = cx
            .try_global::<crate::notifications::desktop::DesktopAlerts>()
            .map(|store| store.remote_heard.keys().cloned().collect())
            .unwrap_or_default();
        if hosts.is_empty() {
            return;
        }
        let id = window.window_handle().window_id();
        let active = window.is_window_active();
        let open: HashSet<WindowId> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        let now = Instant::now();
        let sound_delay = Duration::from_secs(self.sound.delay().unwrap_or(1));
        let post_delay = Duration::from_secs(self.config.notifications.delay_seconds);
        let mut to_post: Vec<(super::Host, TerminalId, News)> = Vec::new();
        for host in hosts {
            // Only windows connected to `host` serve its alerts; clear this
            // window's stale shown-terminal state before skipping so it cannot
            // silence another connected window's finished notifications.
            if !self.core_terminals.answers(&host) {
                if let Some(heard) = cx
                    .default_global::<crate::notifications::desktop::DesktopAlerts>()
                    .remote_heard
                    .get_mut(&host)
                {
                    heard.show(id, HashSet::new(), |window| open.contains(&window));
                }
                continue;
            }
            let page = self.core_terminals.shown.as_ref().map(|(tab, _)| {
                self.core_terminals
                    .tabs
                    .get(tab)
                    .filter(|shown| shown.holds_chats() && shown.host == host)
                    .map(|shown| shown.panes.terminals().into_iter().cloned().collect())
                    .unwrap_or_default()
            });
            let shown = in_front(active, page, None);
            let waiting: Vec<TerminalId> = {
                let store = cx.default_global::<crate::notifications::desktop::DesktopAlerts>();
                let Some(heard) = store.remote_heard.get_mut(&host) else {
                    continue;
                };
                heard.show(id, shown, |window| open.contains(&window));
                if heard.is_idle() {
                    continue;
                }
                heard.waiting().cloned().collect()
            };
            let muted: HashSet<TerminalId> = waiting
                .into_iter()
                .filter(|terminal| self.core_terminal_silenced(&host, terminal, cx))
                .collect();
            let (due_sounds, posts) = {
                let sound_filter = self.sound.notification_filter();
                let store = cx.default_global::<crate::notifications::desktop::DesktopAlerts>();
                let Some(heard) = store.remote_heard.get_mut(&host) else {
                    continue;
                };
                heard.forget_due(|terminal| muted.contains(terminal));
                heard.retain_sounds(sound_filter);
                (
                    heard.take_due(now, sound_delay),
                    heard.take_posts(now, post_delay),
                )
            };
            for (terminal, news, kind) in due_sounds {
                self.sound.play_agent(
                    news.sound(),
                    kind.map(|kind| kind.name()),
                    terminal.as_str(),
                );
            }
            for (terminal, news, _) in posts {
                if !self.has_live_chat_for(&host, &terminal) {
                    to_post.push((host.clone(), terminal, news));
                }
            }
        }
        for (host, terminal, news) in to_post {
            self.post_core_desktop_alert(&host, &terminal, news, window, cx);
        }
    }

    fn build_core_desktop_alert(
        &self,
        host: &super::Host,
        terminal: &TerminalId,
        news: News,
        cx: &mut App,
    ) -> crate::notifications::desktop::DesktopAlert {
        use crate::notifications::desktop::{
            DesktopAlert, DesktopAlertKind, DesktopAlertTarget, DesktopAlerts,
        };
        let info = self.core_terminals.reported(host, terminal);
        let agent_name = info
            .and_then(sheprd_core_client::agent_name)
            .unwrap_or_else(|| crate::i18n::fl!("core-notifications-agent"));
        let agent_icon = {
            let icon =
                crate::icons::AgentIcon::from_identity(Some(&agent_name.to_ascii_lowercase()));
            (icon != crate::icons::AgentIcon::Generic).then_some(icon)
        };
        let task = info.and_then(|i| i.title.clone());
        let workspace = self
            .core_terminals
            .chat_tab_on(host, terminal)
            .and_then(|tab| cx.try_global::<crate::browser::Store>()?.get(tab))
            .and_then(|shown| {
                self.endpoint_index_for_host(host)
                    .map(|idx| self.sessions(idx))
                    .and_then(|sessions| {
                        sessions
                            .workspace(&shown.workspace_id)
                            .map(|ws| ws.label.clone())
                    })
            });
        let kind = match news {
            News::NeedsYou => DesktopAlertKind::Question,
            News::Finished => DesktopAlertKind::Finished,
        };
        let title = match news {
            News::NeedsYou => {
                crate::i18n::fl!("core-notifications-needs-you", agent = agent_name.as_str())
            }
            News::Finished => {
                crate::i18n::fl!("core-notifications-finished", agent = agent_name.as_str())
            }
        };
        let body = [task.as_deref(), workspace.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let host_label = self.host_label_for_host(host);
        let id = cx.default_global::<DesktopAlerts>().alloc_id();
        let now = Instant::now();
        DesktopAlert {
            id,
            tag: format!("core:{}:{terminal}", host.endpoint()),
            kind,
            host_label,
            category_pill: (kind == DesktopAlertKind::Question)
                .then(|| crate::i18n::fl!("notifications-category-approval")),
            agent: agent_icon,
            title: crate::notifications::safe_text(&title, 140),
            digest_line: None,
            body: (!body.is_empty()).then(|| crate::notifications::safe_text(&body, 240)),
            wizz: false,
            target: DesktopAlertTarget::CoreTerminal {
                host: host.clone(),
                terminal: terminal.clone(),
            },
            request: None,
            permission_key: None,
            pr_url: None,
            next_step: None,
            at: std::time::SystemTime::now(),
            expires_at: now + kind.lifetime(),
            paused_remaining: None,
        }
    }

    fn record_core_history(
        &self,
        host: &super::Host,
        terminal: &TerminalId,
        news: News,
        cx: &mut Context<Self>,
    ) {
        if news == News::Finished && !self.config.notifications.finished {
            return;
        }
        let alert = self.build_core_desktop_alert(host, terminal, news, cx);
        let fallback_host = crate::i18n::fl!("notifications-host-local");
        cx.default_global::<crate::notifications::desktop::DesktopAlerts>()
            .record_history(&alert, &fallback_host);
    }

    fn post_core_desktop_alert(
        &mut self,
        host: &super::Host,
        terminal: &TerminalId,
        news: News,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if news == News::Finished && !self.config.notifications.finished {
            return;
        }
        let alert = self.build_core_desktop_alert(host, terminal, news, cx);
        self.dispatch_desktop_alert(alert, window, cx);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
