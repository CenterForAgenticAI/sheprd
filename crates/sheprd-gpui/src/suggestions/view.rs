//! A window's side of suggestions: noticing the person is back, the
//! Welcome back card, and taking, hiding, or dismissing a suggestion.

use super::{Action, Kind, Store, Suggestion, store::LATER_FOR};
use crate::{
    SheprdWindow,
    capacity::{Page as UsagePage, View},
    i18n::fl,
    menu::Page,
    sidebar::ActivityPanel,
    window::Flash,
};
use gpui::{Context, Window};
use sheprd_chat_protocol::Agent;
use std::time::{Duration, SystemTime};

/// Input this recent means the person is at the window.
const PRESENT: Duration = Duration::from_secs(60);

/// What a window shows of the suggestions.
#[derive(Default)]
pub(crate) struct Shown {
    /// The status bar chip's list is open.
    pub(crate) popover: bool,
    /// How long the person was gone, while the Welcome back card shows.
    pub(super) away: Option<Duration>,
    /// The store's revision this window last drew.
    revision: u64,
}

/// The suggestion offered after `gone` away, starting an agent with `prompt`.
pub(super) fn away(gone: Duration, prompt: String, now: SystemTime) -> Suggestion {
    let hours = (gone.as_secs() / 3600).max(1);
    Suggestion {
        key: format!(
            "away-{}",
            now.duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs())
        ),
        kind: Kind::Away,
        title: fl!("suggestions-away-title"),
        reason: fl!("suggestions-away-reason", hours = hours),
        action: Action::Chat {
            agent: None,
            prompt,
        },
        at: now,
        hidden_until: None,
    }
}

impl SheprdWindow {
    /// Runs every tick: records that the person is here, welcomes them back
    /// after an absence, reads usage when due, and redraws when the list
    /// changed.
    pub(crate) fn tick_suggestions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.config.suggestions.clone();
        let present = self.active && self.last_input.is_some_and(|at| at.elapsed() < PRESENT);
        if present
            && let Some(gone) = Store::update(cx, |store| {
                store.seen(SystemTime::now(), config.away_after())
            })
        {
            self.welcome_back(gone, window, cx);
        }
        Store::update(cx, |store| store.retain_kinds(|kind| config.offers(kind)));
        self.poll_usage_spike(cx);
        let revision = Store::of(cx).map_or(0, Store::revision);
        if revision != self.suggestions.revision {
            self.suggestions.revision = revision;
            if self.suggestion_count(cx) == 0 {
                self.suggestions.popover = false;
                // Another window, a command, or Settings took the last one.
                if self.menu.page == Some(Page::WelcomeBack) {
                    self.dismiss_menu(window, cx);
                }
            }
            cx.notify();
        }
    }

    /// How many suggestions the window shows now.
    pub(crate) fn suggestion_count(&self, cx: &gpui::App) -> usize {
        if !self.config.suggestions.enabled {
            return 0;
        }
        Store::of(cx).map_or(0, |store| store.shown(SystemTime::now()).count())
    }

    /// The suggestions the window shows now, newest first.
    pub(super) fn shown_suggestions(&self, cx: &gpui::App) -> Vec<Suggestion> {
        if !self.config.suggestions.enabled {
            return Vec::new();
        }
        Store::of(cx).map_or_else(Vec::new, |store| {
            store.shown(SystemTime::now()).cloned().collect()
        })
    }

    /// Offers the agent for an absence of `gone`, then shows the Welcome
    /// back card when there is something to suggest and no dialog is open.
    fn welcome_back(&mut self, gone: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let now = SystemTime::now();
        let prompt = self.config.suggestions.away_prompt();
        // A new absence replaces the last one's suggestion.
        Store::update(cx, |store| {
            store.retain_kinds(|kind| kind != Kind::Away);
            store.offer(away(gone, prompt, now))
        });
        if self.suggestion_count(cx) == 0
            || self.menu.page.is_some()
            || self.tour.is_open()
            || !self.open_menu(window, cx)
        {
            return;
        }
        self.suggestions.popover = false;
        self.suggestions.away = Some(gone);
        self.menu.page = Some(Page::WelcomeBack);
        cx.notify();
    }

    /// Shows the Welcome back card with the suggestions waiting, as after
    /// an absence of `gone`; for `suggest show` and captures.
    pub(crate) fn open_welcome_back(
        &mut self,
        gone: Option<Duration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.menu.page != Some(Page::WelcomeBack) && !self.open_menu(window, cx) {
            return false;
        }
        self.suggestions.popover = false;
        self.suggestions.away = gone;
        self.menu.page = Some(Page::WelcomeBack);
        cx.notify();
        true
    }

    /// Closes the card or the list that showed a suggestion just handled.
    fn close_suggestion_surfaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let none_left = self.suggestion_count(cx) == 0;
        if none_left {
            self.suggestions.popover = false;
        }
        if self.menu.page == Some(Page::WelcomeBack) && none_left {
            self.dismiss_menu(window, cx);
        }
        cx.notify();
    }

    /// Takes the suggestion of `key`: does what it offers, and it goes.
    pub(crate) fn take_suggestion(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = Store::of(cx)
            .and_then(|store| store.all().iter().find(|item| item.key == key))
            .and_then(|item| match item.action {
                Action::Open { panel } => self.panel_unavailable(panel),
                Action::Chat { .. } => None,
            });
        // A section the window cannot show now keeps its suggestion, and
        // says why rather than closing on nothing.
        if let Some(why) = hidden {
            return self.show_flash(Flash::hint(why), cx);
        }
        let Some(suggestion) = Store::update(cx, |store| store.take(key)) else {
            return;
        };
        self.suggestions.popover = false;
        if self.menu.page == Some(Page::WelcomeBack) {
            self.dismiss_menu(window, cx);
        }
        match suggestion.action {
            Action::Open { panel } => self.open_suggested_panel(panel, window, cx),
            Action::Chat { agent, prompt } => {
                self.start_suggested_chat(agent.as_deref(), prompt, cx);
            }
        }
        cx.notify();
    }

    /// Hides the suggestion of `key` for a few hours.
    pub(crate) fn later_suggestion(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let until = SystemTime::now() + LATER_FOR;
        Store::update(cx, |store| store.later(key, until));
        self.close_suggestion_surfaces(window, cx);
    }

    /// Dismisses the suggestion of `key`; its key is not offered for a day.
    pub(crate) fn dismiss_suggestion(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = SystemTime::now();
        Store::update(cx, |store| store.dismiss(key, now));
        self.close_suggestion_surfaces(window, cx);
    }

    /// Why the window cannot show `panel` now, if it cannot: its section is
    /// turned off, or the activity bar is off or hidden by zen mode.
    pub(super) fn panel_unavailable(&self, panel: ActivityPanel) -> Option<String> {
        let name = crate::sidebar::activity_label(panel).to_string();
        if !self.activity_panel_listed(panel) {
            return Some(fl!("suggestions-panel-hidden", panel = name));
        }
        (panel != ActivityPanel::Workspaces && !self.activity_bar_leads())
            .then(|| fl!("suggestions-panel-no-bar", panel = name))
    }

    fn open_suggested_panel(
        &mut self,
        panel: ActivityPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(why) = self.panel_unavailable(panel) {
            return self.show_flash(Flash::hint(why), cx);
        }
        if panel == ActivityPanel::Usage {
            let view = View {
                page: UsagePage::Tokens,
                ..self.machines.view
            };
            self.set_machines_view(view, cx);
        }
        self.show_activity_panel(panel, window, cx);
    }

    /// The agent a suggestion starts: the one it names, else Claude when the
    /// window offers it, else the first one offered.
    pub(super) fn suggested_agent(&self, named: Option<&str>) -> Option<Agent> {
        if let Some(name) = named {
            return name.parse().ok();
        }
        let agents = self.chat_agents();
        agents
            .iter()
            .copied()
            .find(|agent| *agent == Agent::Claude)
            .or_else(|| agents.first().copied())
    }

    /// Starts a chat with `prompt` as its first message. Says so at once,
    /// as the brief is written off the UI thread first.
    fn start_suggested_chat(
        &mut self,
        named: Option<&str>,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let Some(agent) = self.suggested_agent(named) else {
            return self.show_flash(Flash::warning(fl!("suggestions-no-agent")), cx);
        };
        let starting = fl!("suggestions-starting", agent = agent.display_name());
        self.show_flash(Flash::hint(starting), cx);
        let write = cx
            .background_executor()
            .spawn(async move { crate::chat::brief::Brief::write(&prompt, None) });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            this.update(cx, |this, cx| match written {
                Ok(brief) => this.start_chat_with_brief(agent, brief, cx),
                Err(error) => {
                    let text = fl!("chat-start-failed", error = error.to_string());
                    this.show_flash(Flash::warning(text), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// For captures: offers `suggestions` as if just found.
    #[cfg(any(test, feature = "integration-test"))]
    pub(crate) fn offer_suggestions(
        &mut self,
        suggestions: Vec<Suggestion>,
        cx: &mut Context<Self>,
    ) {
        Store::update(cx, |store| {
            for suggestion in suggestions.into_iter().rev() {
                store.offer(suggestion);
            }
        });
        cx.notify();
    }
}
