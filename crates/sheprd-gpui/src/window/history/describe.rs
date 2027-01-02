//! Human-readable titles, context subtitles, and icons for navigation stops,
//! shared by the Back/Forward tooltips and history popup menu.

use super::trail::Stop;
use crate::{
    SheprdWindow,
    browser::{Location, Store, Tab},
    i18n::fl,
    sidebar,
};
use gpui::{App, SharedString};

/// How one navigation stop reads in a tooltip or history menu row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StopSummary {
    pub(crate) title: SharedString,
    pub(crate) detail: Option<SharedString>,
    pub(crate) icon: &'static str,
}

impl SheprdWindow {
    pub(crate) fn describe_stop(&self, stop: &Stop, cx: &App) -> StopSummary {
        match stop {
            Stop::Activity(panel) => StopSummary {
                title: sidebar::activity_label(*panel),
                detail: None,
                icon: sidebar::activity_icon(*panel),
            },
            Stop::ModApp(name) => {
                let title = self
                    .mods
                    .get(name)
                    .and_then(|entry| entry.activity())
                    .map(|activity| activity.title.clone())
                    .unwrap_or_else(|| name.clone());
                StopSummary {
                    title: title.into(),
                    detail: None,
                    icon: "icons/settings.svg",
                }
            }
            Stop::HerdrPane { endpoint, pane, .. } => self.describe_herdr_pane(endpoint, pane),
            Stop::CorePane {
                endpoint,
                workspace,
                tab,
                terminal,
            } => self.describe_core_pane(endpoint, workspace, *tab, terminal, cx),
            Stop::CoreShell { endpoint, terminal } => {
                let title = self
                    .core_fallback_view()
                    .filter(|view| view.read(cx).terminal() == terminal)
                    .and_then(|view| view.read(cx).title().map(str::to_owned))
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| fl!("sidebar-activity-workspaces"));
                StopSummary {
                    title: single_line(&title),
                    detail: self.host_detail(endpoint, None),
                    icon: "icons/terminal.svg",
                }
            }
            Stop::PageTab {
                endpoint,
                workspace,
                tab,
            } => self.describe_page_tab(endpoint, workspace, *tab, cx),
            Stop::KeptWorkspace {
                endpoint,
                workspace,
            } => {
                let title = self
                    .workspace_label_for(endpoint, workspace)
                    .unwrap_or_else(|| fl!("sidebar-activity-workspaces"));
                StopSummary {
                    title: single_line(&title),
                    detail: self.host_detail(endpoint, None),
                    icon: "icons/terminal.svg",
                }
            }
            Stop::Workspaces => StopSummary {
                title: sidebar::activity_label(sidebar::ActivityPanel::Workspaces),
                detail: None,
                icon: sidebar::activity_icon(sidebar::ActivityPanel::Workspaces),
            },
        }
    }

    fn describe_herdr_pane(&self, endpoint_id: &str, pane_id: &str) -> StopSummary {
        let live = self.endpoint_live(endpoint_id);
        let Some(snapshot) = live.and_then(|live| live.snapshot.as_deref()) else {
            return StopSummary {
                title: fl!("sidebar-activity-workspaces").into(),
                detail: self.host_detail(endpoint_id, None),
                icon: "icons/terminal.svg",
            };
        };
        let pane = snapshot.panes.iter().find(|p| p.pane_id == pane_id);
        let tab = pane.and_then(|pane| snapshot.tabs.iter().find(|t| t.tab_id == pane.tab_id));
        let workspace_name = pane
            .and_then(|pane| {
                snapshot
                    .workspaces
                    .iter()
                    .find(|w| w.workspace_id == pane.workspace_id)
            })
            .map(|w| w.label.as_str())
            .filter(|label| !label.is_empty());
        let icon = snapshot
            .agents
            .iter()
            .find(|agent| agent.pane_id == pane_id)
            .map(|agent| sidebar::agent_icon(agent, snapshot, &self.config.sidebar_style).path())
            .unwrap_or("icons/terminal.svg");
        let title = pane
            .and_then(|pane| pane.label.as_deref())
            .filter(|label| !label.trim().is_empty())
            .map(single_line)
            .or_else(|| {
                tab.map(|tab| {
                    let label = self.strip_label(snapshot, tab);
                    single_line(label.as_ref())
                })
            })
            .or_else(|| workspace_name.map(single_line))
            .unwrap_or_else(|| fl!("sidebar-activity-workspaces").into());
        let detail = self.host_detail(
            endpoint_id,
            workspace_name.filter(|name| *name != title.as_ref()),
        );
        StopSummary {
            title,
            detail,
            icon,
        }
    }

    fn describe_core_pane(
        &self,
        endpoint_id: &str,
        workspace_id: &str,
        tab_id: crate::browser::TabId,
        terminal: &sheprd_backend::TerminalId,
        cx: &App,
    ) -> StopSummary {
        let stored = cx.try_global::<Store>().and_then(|store| store.get(tab_id));
        let pane_title = self
            .core_pane_title(tab_id, terminal, cx)
            .filter(|title| !title.trim().is_empty());
        let custom_name = stored.and_then(|tab| match &tab.location {
            Some(Location::CoreTerminal { names, name, .. }) => names
                .get(terminal)
                .or(name.as_ref())
                .filter(|label| !label.trim().is_empty())
                .cloned(),
            _ => None,
        });
        let tab_label = stored
            .map(Tab::label)
            .filter(|label| !label.trim().is_empty());
        let workspace_name = self.workspace_label_for(endpoint_id, workspace_id);
        let title = custom_name
            .or(pane_title)
            .or(tab_label)
            .or_else(|| workspace_name.clone())
            .unwrap_or_else(|| fl!("sidebar-activity-workspaces"));
        let title = single_line(&title);
        let detail = self.host_detail(
            endpoint_id,
            workspace_name
                .as_deref()
                .filter(|name| *name != title.as_ref()),
        );
        StopSummary {
            title,
            detail,
            icon: "icons/terminal.svg",
        }
    }

    fn describe_page_tab(
        &self,
        endpoint_id: &str,
        workspace_id: &str,
        tab_id: crate::browser::TabId,
        cx: &App,
    ) -> StopSummary {
        let stored = cx.try_global::<Store>().and_then(|store| store.get(tab_id));
        let title = stored
            .map(Tab::label)
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| fl!("browser-tab-new"));
        let title = single_line(&title);
        let icon = stored.map(tab_icon).unwrap_or("icons/globe.svg");
        let workspace_name = self.workspace_label_for(endpoint_id, workspace_id);
        let detail = self.host_detail(
            endpoint_id,
            workspace_name
                .as_deref()
                .filter(|name| *name != title.as_ref()),
        );
        StopSummary {
            title,
            detail,
            icon,
        }
    }

    pub(crate) fn workspace_label_for(
        &self,
        endpoint_id: &str,
        workspace_id: &str,
    ) -> Option<String> {
        let endpoint = self.endpoints.iter().find(|e| e.id == endpoint_id)?;
        let scope = crate::browser::scope(endpoint);
        if let Some(workspace) = self
            .core_terminals
            .session_of(&scope)
            .and_then(|session| session.workspace(workspace_id))
            && !workspace.label.trim().is_empty()
        {
            return Some(workspace.label.clone());
        }
        self.endpoint_live(endpoint_id)?
            .snapshot
            .as_deref()?
            .workspaces
            .iter()
            .find(|w| w.workspace_id == workspace_id)
            .map(|w| w.label.clone())
            .filter(|label| !label.trim().is_empty())
    }

    fn host_detail(&self, endpoint_id: &str, workspace: Option<&str>) -> Option<SharedString> {
        let host = (self.endpoints.len() > 1)
            .then(|| {
                self.endpoints
                    .iter()
                    .find(|e| e.id == endpoint_id)
                    .map(|e| e.label.as_str())
            })
            .flatten()
            .filter(|label| !label.trim().is_empty());
        match (workspace, host) {
            (Some(workspace), Some(host)) => Some(format!("{workspace} · {host}").into()),
            (Some(workspace), None) => Some(single_line(workspace)),
            (None, Some(host)) => Some(single_line(host)),
            (None, None) => None,
        }
    }
}

fn tab_icon(tab: &Tab) -> &'static str {
    if let Some(editor) = tab.place.editor() {
        return editor.icon();
    }
    match &tab.location {
        Some(Location::Web { .. }) | None => "icons/globe.svg",
        Some(Location::Local { .. } | Location::HostFile { .. }) => "icons/file.svg",
        Some(Location::Review { .. }) => "icons/diff-unified.svg",
        Some(Location::Orchestrator { .. }) => "icons/issue.svg",
        Some(Location::Code { .. }) => "icons/code.svg",
        Some(Location::Devices | Location::Machine { .. } | Location::RemoteMachine { .. }) => {
            "icons/computer.svg"
        }
        Some(Location::DemoJournal) => "icons/sparkles.svg",
        Some(Location::CoreTerminal { .. }) => "icons/terminal.svg",
    }
}

fn single_line(text: &str) -> SharedString {
    let trimmed = text.trim();
    if !trimmed.contains(['\n', '\r', '\t']) {
        return trimmed.to_owned().into();
    }
    trimmed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .into()
}
