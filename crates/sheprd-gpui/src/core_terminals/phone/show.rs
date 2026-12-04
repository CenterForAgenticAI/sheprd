//! A phone near this computer shows a chat here: the person reading it on
//! the phone sat down at this desk. The window holding its pane opens it as
//! a click on its agents-panel row does, and comes to the front.

use super::super::{CoreTerminals, Host, TabId};
use crate::{SheprdWindow, browser::Scope};
use gpui::{Context, Window};
use sheprd_backend::TerminalId;
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::layout::{Answer, Ask, Failure, HerdrCloseTarget, Op};
use std::path::Path;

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

impl SheprdWindow {
    /// Shows the pane `ask` names and brings this window forward; `None`
    /// when another window holds it.
    pub(super) fn phone_show(
        &mut self,
        ask: &Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Answer> {
        let shown = match &ask.op {
            Op::Show => self.phone_show_tab(ask, window, cx)?,
            Op::ShowHerdrPane { pane, target } => {
                let endpoint = self.herdr_endpoint(target)?;
                self.open_agent_row(&endpoint, pane, cx)
            }
            _ => return None,
        };
        // An open dialog keeps the window as it is.
        if !shown {
            return Some(Answer::Failed(Failure::Refused));
        }
        cx.activate(true);
        window.activate_window();
        cx.notify();
        Some(Answer::Done)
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
}
