//! Launch from the right-clicked checkout, never from whichever tab has focus.
use super::{Label, SheprdWindow, WorkspaceMenuAction};
use crate::{
    agent_favorites::{AgentFavorites, Starred},
    i18n::{Localize, fl},
    window::Flash,
};
use gpui::{Context, Window};
use sheprd_session::Keeper;
use std::{path::PathBuf, time::SystemTime};

impl SheprdWindow {
    pub(super) fn add_workspace_launchers(&self, items: &mut Vec<(WorkspaceMenuAction, Label)>) {
        // Neither is a star, which the space's agent takes in any folder.
        if let Some((_, starred)) = self.menu_favorite() {
            items.push(if starred.favorite {
                (WorkspaceMenuAction::Favorite(false), Label::UNFAVORITE)
            } else {
                (WorkspaceMenuAction::Favorite(true), Label::FAVORITE)
            });
        }
        if let Some((_, waits)) = &self.menu.space_alert {
            items.push(if *waits {
                (WorkspaceMenuAction::Alert(false), Label::CANCEL_ALERT)
            } else {
                (WorkspaceMenuAction::Alert(true), Label::ALERT)
            });
        }
        // Grouping is no launcher, but closes both menus' lists the same way.
        if self.menu.space_groupable {
            items.push((WorkspaceMenuAction::MoveToGroup, Label::MOVE_TO_GROUP));
        }
        if self
            .menu
            .target
            .as_ref()
            .is_none_or(|target| target.worktree.is_none())
        {
            return;
        }
        if !self.chat_agents().is_empty() {
            items.push((WorkspaceMenuAction::NewChat, Label::NEW_CHAT));
        }
        if self.local_menu_folder().is_some() {
            items.push((WorkspaceMenuAction::RevealFolder, Label::REVEAL_FOLDER));
        }
    }

    /// The one agent of the menu's space, by name and as favorites know it.
    /// `None` with several, as the row could not say which it stars.
    fn menu_favorite(&self) -> Option<(String, Starred)> {
        if !self.menu_target_current() {
            return None;
        }
        self.workspace_favorite(&self.menu.target.as_ref()?.id)
    }

    /// Stars or unstars the space's agent, then closes the menu and says so:
    /// the agents panel that shows its star may be hidden.
    pub(super) fn set_menu_favorite(
        &mut self,
        favorite: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.menu_favorite();
        self.dismiss_menu(window, cx);
        // The agent ended, or another joined it, while the menu was open.
        let Some((agent, starred)) = found else {
            return;
        };
        AgentFavorites::set(cx, &starred.endpoint, starred.key, favorite);
        let text = if favorite {
            fl!("agent-favorites-added", agent = agent)
        } else {
            fl!("agent-favorites-removed", agent = agent)
        };
        self.show_flash(Flash::success(text), cx);
    }

    /// Asks for an alert when the space's agents finish, or cancels it.
    pub(super) fn set_menu_alert(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .menu_target_current()
            .then(|| self.menu.space_alert.take())
            .flatten();
        self.dismiss_menu(window, cx);
        if let Some((target, _)) = target {
            self.set_finish_alert(target, on, cx);
        }
    }

    fn local_menu_folder(&self) -> Option<PathBuf> {
        if !self.menu_target_current() || self.selected_endpoint != 0 || self.selected_is_remote() {
            return None;
        }
        let folder = match self.menu.target.as_ref()?.keeper {
            Keeper::App => self.kept_pr_workspace()?.cwd,
            Keeper::Herdr1 if self.live.local_daemon_peer && self.live.status.is_connected() => {
                self.menu_target_workspace()?.new_workspace_cwd.clone()
            }
            Keeper::Herdr1 => return None,
        };
        let path = PathBuf::from(folder);
        path.is_absolute().then_some(path)
    }

    pub(super) fn reveal_workspace_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.local_menu_folder();
        self.dismiss_menu(window, cx);
        if let Some(path) = path {
            cx.reveal_path(&path);
        } else {
            self.show_flash(Flash::warning(fl!("pr-menu-workspace-changed")), cx);
        }
    }

    pub(super) fn launch_workspace_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agent = self.suggested_chat_agent(&self.chat_agents(), SystemTime::now());
        let Some(pick) = agent else {
            self.dismiss_menu(window, cx);
            self.show_flash(
                Flash::warning(fl!(
                    "fan-out-no-agents",
                    host = self.endpoints[self.selected_endpoint].label.as_str()
                )),
                cx,
            );
            return;
        };
        let agent = pick.chosen;
        let target = self
            .menu
            .target
            .as_ref()
            .filter(|_| self.menu_target_current());
        let result = match target.map(|target| target.keeper) {
            Some(Keeper::App) => self.kept_pr_workspace().map(|workspace| {
                let endpoint = &self.endpoints[self.selected_endpoint];
                let host = endpoint.id.clone();
                let connection = endpoint.connection.target.clone();
                self.start_chat_in_existing_workspace_with_settings(
                    &host,
                    &connection,
                    &workspace.id,
                    agent,
                    None,
                    true,
                    cx,
                )
                .map(|opened| opened.is_some())
            }),
            Some(Keeper::Herdr1) => {
                let workspace = self
                    .menu_target_workspace()
                    .map(|row| (row.workspace_id.clone(), row.new_workspace_cwd.clone()));
                workspace.map(|(id, cwd)| self.start_checkout_chat(agent, &id, &cwd).map(|()| true))
            }
            None => None,
        };
        self.dismiss_menu(window, cx);
        match result {
            Some(Ok(true)) => self.show_flash(
                Flash::hint(fl!("chat-home-starting", agent = agent.display_name())),
                cx,
            ),
            Some(Err(error)) => self.show_flash(
                Flash::warning(fl!("chat-start-failed", error = error.localize())),
                cx,
            ),
            _ => self.show_flash(Flash::warning(fl!("pr-menu-workspace-changed")), cx),
        }
    }
}

impl SheprdWindow {
    /// Opens the orchestrator over the workspace menu's checkout.
    pub(super) fn open_menu_orchestrator(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = &self.menu.target {
            let workspace = target.id.clone();
            let folder = self.workspace_folder(&workspace);
            self.open_orchestrator_in(workspace, folder, window, cx);
        }
    }
}
