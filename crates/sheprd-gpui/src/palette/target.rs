//! Where a palette action runs: the session, workspace, tab and pane
//! focused when the palette opened, checked again before the action goes.

use serde_json::{Value, json};
use sheprd_client::{
    protocol::{ClientShellCommandAction, ClientShellSnapshot},
    scrollback::SelectionReadParams,
};

use super::Error;
use crate::Result;

#[derive(Clone)]
pub(super) struct Target {
    pub(super) boot: String,
    pub(super) workspace: Option<String>,
    pub(super) tab: Option<String>,
    pub(super) pane: Option<String>,
    /// The focused pane's highlight when the target was captured, which a
    /// plugin action receives as its selected text.
    pub(super) selection: Option<SelectionReadParams>,
}

impl Target {
    pub(super) fn capture(
        snapshot: &ClientShellSnapshot,
        selection: Option<SelectionReadParams>,
    ) -> Self {
        Self {
            boot: snapshot.boot_id.clone(),
            workspace: snapshot.focused_workspace_id.clone(),
            tab: snapshot.focused_tab_id.clone(),
            pane: snapshot.focused_pane_id.clone(),
            selection,
        }
    }

    pub(super) fn validate_boot(&self, snapshot: &ClientShellSnapshot) -> Result<()> {
        if self.boot.is_empty() || self.boot != snapshot.boot_id {
            return Err(Error::SessionChanged.into());
        }
        Ok(())
    }

    pub(super) fn workspace_exists(&self, snapshot: &ClientShellSnapshot, id: &str) -> Result<()> {
        self.validate_boot(snapshot)?;
        if !snapshot.workspaces.iter().any(|w| w.workspace_id == id) {
            return Err(Error::WorkspaceRemoved.into());
        }
        Ok(())
    }

    pub(super) fn invocation(
        &self,
        snapshot: &ClientShellSnapshot,
        id: &str,
        action: ClientShellCommandAction,
    ) -> Result<Value> {
        self.validate_boot(snapshot)?;
        if action == ClientShellCommandAction::Unknown {
            return Err(crate::Error::UnsupportedCommand);
        }
        if !snapshot
            .commands
            .iter()
            .any(|c| c.command_id == id && c.action == action)
        {
            return Err(Error::CommandChanged.into());
        }
        if let Some(id) = &self.workspace {
            self.workspace_exists(snapshot, id)?;
        }
        if let Some(id) = &self.tab
            && !snapshot
                .tabs
                .iter()
                .any(|t| t.tab_id == *id && self.workspace.as_ref() == Some(&t.workspace_id))
        {
            return Err(Error::TabRemoved.into());
        }
        if let Some(id) = &self.pane
            && !snapshot.panes.iter().any(|p| {
                p.pane_id == *id
                    && self.workspace.as_ref() == Some(&p.workspace_id)
                    && self.tab.as_ref() == Some(&p.tab_id)
            })
        {
            return Err(Error::PaneRemoved.into());
        }
        let mut params = json!({"command_id": id});
        for (key, value) in [
            ("workspace_id", &self.workspace),
            ("tab_id", &self.tab),
            ("pane_id", &self.pane),
        ] {
            if let Some(value) = value {
                params[key] = json!(value);
            }
        }
        // Herdr reads the selection only for plugin actions, and only from
        // the pane the command targets.
        if action == ClientShellCommandAction::PluginAction
            && let Some(selection) = &self.selection
            && self.pane.as_ref() == Some(&selection.pane_id)
        {
            params["selection"] = serde_json::to_value(selection)?;
        }
        Ok(params)
    }
}
