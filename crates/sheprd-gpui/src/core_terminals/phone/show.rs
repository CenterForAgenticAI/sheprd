//! A phone near this computer shows a chat here: the person reading it on
//! the phone sat down at this desk. The window holding its pane opens it as
//! a click on its agents-panel row does, and comes to the front once it
//! shows, which for a Herdr 1 pane is when its daemon has moved the focus.

use super::super::{CoreTerminals, Host, TabId};
use crate::{SheprdWindow, browser::Scope, remote::supervisor::Supervisor};
use gpui::{Context, Window};
use sheprd_backend::TerminalId;
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::{
    changes::AskId,
    layout::{Answer, Ask, Failure, HerdrCloseTarget, Op},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

impl CoreTerminals {
    /// Makes the phone's terminal the pane in use of its local tab, and
    /// names that tab; `None` when this window holds no such pane.
    pub(in crate::core_terminals) fn phone_select(&mut self, ask: &Ask) -> Option<TabId> {
        let terminal = TerminalId::new(ask.terminal.as_str()).ok()?;
        let (tab, shown) = self
            .tabs
            .iter_mut()
            .find(|(tab, shown)| tab.number() == ask.tab && shown.host == Host::Local)?;
        if !shown.panes.contains(&terminal) {
            return None;
        }
        // A zoom on another pane would hide the one asked for.
        if shown.zoom.is_open() && shown.zoomed.as_ref() != Some(&terminal) {
            shown.set_zoom(None);
        }
        shown.activate(terminal);
        Some(*tab)
    }
}

/// How long a phone's show of a Herdr 1 pane may take to land: inside the
/// daemon's own wait, so the phone hears why rather than a timeout.
const SHOW_WAIT: Duration = Duration::from_secs(8);

/// A phone's show of a Herdr 1 pane whose navigation was sent, answered
/// once the pane is the one on screen, or failed past [`SHOW_WAIT`].
#[derive(Debug)]
pub(in crate::core_terminals) struct PendingShow {
    id: AskId,
    endpoint: String,
    pane: String,
    since: Instant,
}

impl SheprdWindow {
    /// Shows the pane `ask` names and brings this window forward; `None`
    /// when another window holds it, `Some(None)` when the answer comes
    /// once its navigation lands ([`Self::answer_phone_show`]).
    pub(super) fn phone_show(
        &mut self,
        ask: &Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Option<Answer>> {
        match &ask.op {
            Op::Show => {
                // An open dialog keeps the window as it is.
                if !self.phone_show_tab(ask, window, cx)? {
                    return Some(Some(Answer::Failed(Failure::Refused)));
                }
                Self::raise(window, cx);
                Some(Some(Answer::Done))
            }
            Op::ShowHerdrPane { pane, target } => {
                let endpoint = self.herdr_endpoint(target)?;
                if !self.open_agent_row(&endpoint, pane, cx) {
                    return Some(Some(Answer::Failed(Failure::Refused)));
                }
                if self.herdr_pane_shown(&endpoint, pane) {
                    Self::raise(window, cx);
                    return Some(Some(Answer::Done));
                }
                // A newer show takes the place of one still landing.
                if let Some(earlier) = self.core_terminals.phone_show.take() {
                    Supervisor::send_layout_answer(
                        cx,
                        earlier.id,
                        Answer::Failed(Failure::Refused),
                    );
                }
                self.core_terminals.phone_show = Some(PendingShow {
                    id: ask.id,
                    endpoint,
                    pane: pane.clone(),
                    since: Instant::now(),
                });
                // Nothing may draw meanwhile: look again once it is late.
                let timer = cx.background_executor().timer(SHOW_WAIT);
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
                Some(None)
            }
            _ => None,
        }
    }

    /// Tells the daemon how a phone's show of a Herdr 1 pane went, once its
    /// pane is on screen or it is late; the window comes forward with it.
    pub(in crate::core_terminals) fn answer_phone_show(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.answer_phone_show_at(Instant::now(), window, cx);
    }

    pub(crate) fn answer_phone_show_at(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = &self.core_terminals.phone_show else {
            return;
        };
        let shown = self.herdr_pane_shown(&pending.endpoint, &pending.pane);
        if !shown && now.saturating_duration_since(pending.since) < SHOW_WAIT {
            return;
        }
        let Some(pending) = self.core_terminals.phone_show.take() else {
            return;
        };
        let answer = if shown {
            Self::raise(window, cx);
            Answer::Done
        } else {
            Answer::Failed(Failure::Gone)
        };
        Supervisor::send_layout_answer(cx, pending.id, answer);
    }

    /// Brings this window, and the app, to the front.
    fn raise(window: &mut Window, cx: &mut Context<Self>) {
        cx.activate(true);
        window.activate_window();
        cx.notify();
    }

    /// Switches to the workspace of the phone's Herdr 2 tab, shows the tab,
    /// and gives its pane the keyboard.
    fn phone_show_tab(
        &mut self,
        ask: &Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let stored = cx
            .try_global::<crate::browser::Store>()?
            .get(TabId::from(ask.tab))
            .cloned()?;
        let index = self.endpoint_showing(&stored.scope, &stored.workspace_id)?;
        if self.menu.page.is_some() {
            return Some(false);
        }
        let tab = self.core_terminals.phone_select(ask)?;
        self.go_to_workspace(index, &stored.workspace_id, cx);
        self.show_browser_tab(tab, window, cx);
        self.focus_core_terminal(tab, window, cx);
        Some(true)
    }

    /// The endpoint connected to the Herdr 1 daemon `target` names.
    fn herdr_endpoint(&self, target: &HerdrCloseTarget) -> Option<String> {
        let endpoint = match target {
            HerdrCloseTarget::Local { scope } => {
                let wanted = Scope::local(Path::new(scope.strip_prefix("local:")?));
                self.endpoints
                    .iter()
                    .find(|endpoint| crate::browser::scope(endpoint) == wanted)
            }
            HerdrCloseTarget::Wsl { distro, session } => self.endpoints.iter().find(|endpoint| {
                matches!(
                    &endpoint.connection.target,
                    ConnectTarget::Wsl { distro: d, session: s } if d == distro && s == session
                )
            }),
        }?;
        Some(endpoint.id.clone())
    }

    /// Whether a phone's show of a Herdr 1 pane waits to land.
    #[cfg(test)]
    pub(crate) fn phone_show_waiting(&self) -> bool {
        self.core_terminals.phone_show.is_some()
    }
}
