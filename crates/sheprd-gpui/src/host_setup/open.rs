//! A main window's side of a setup: which hosts and folders it covers, the
//! setup window it opens, and the sign-in tabs it opens for that window.

use crate::host_setup::{HostRow, Read, SetupScope, view};
use crate::{
    NavigationTarget, SheprdWindow,
    automations::Machine,
    browser::scope,
    cloud_setup::Agent,
    core_terminals::Purpose,
    i18n::fl,
    teleport::Host,
    window::{Flash, main_window::MainWindow},
};
use gpui::{Context, Window};
use sheprd_backend::Spawn;

impl SheprdWindow {
    /// Opens the setup window, or brings up the one already open; a setup
    /// that ended starts again. Returns the labels of the hosts it covers.
    pub(crate) fn open_host_setup(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let hosts = self.host_setup_hosts();
        let labels = hosts.iter().map(|host| host.label.clone()).collect();
        let roots = self.host_setup_roots();
        let origin = MainWindow::of(window, cx);
        // Menu actions run inside this window's update; a window opens after.
        cx.defer(move |cx| view::open(hosts, SetupScope::Mirror(roots), origin, cx));
        labels
    }

    /// Compute the same proven route selection once per sidebar render
    /// and again on activation, when the host may already be repaired.
    pub(crate) fn missing_suite_machines(
        &self,
        cx: &gpui::App,
    ) -> std::collections::HashSet<Machine> {
        if !self.remote_updates.has_missing_suite() {
            return Default::default();
        }
        self.update_hosts(cx)
            .into_iter()
            .filter(|host| host.missing_suite())
            .map(|host| host.machine.clone())
            .collect()
    }

    /// Scope repair to the exact missing machines. Never include this
    /// computer's repositories or third-party agents in the repair.
    pub(crate) fn review_missing_suites(&mut self, only: Option<&Machine>, cx: &mut Context<Self>) {
        let missing = self.missing_suite_machines(cx);
        let hosts: Vec<_> = self
            .host_setup_hosts()
            .into_iter()
            .filter(|row| {
                only.is_none_or(|machine| machine == &row.machine) && missing.contains(&row.machine)
            })
            .collect();
        if hosts.is_empty() {
            self.show_host_updates(cx);
            return;
        }
        cx.defer(move |cx| view::open(hosts, SetupScope::Suite, None, cx));
    }

    /// Every enabled device on another machine that runs host scripts, each
    /// machine once, in the window's device order.
    fn host_setup_hosts(&self) -> Vec<HostRow> {
        let mut hosts = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for endpoint in self.endpoints.iter().filter(|endpoint| endpoint.enabled) {
            let target = &endpoint.connection.target;
            let Some(machine) = Machine::of(target).filter(|machine| !machine.is_local()) else {
                continue;
            };
            if seen.contains(&machine) {
                continue;
            }
            let Ok(host) = Host::new(target) else {
                continue;
            };
            seen.insert(machine.clone());
            hosts.push(HostRow {
                machine,
                label: endpoint.label.clone(),
                endpoint: endpoint.id.clone(),
                scope: scope(endpoint),
                target: target.clone(),
                host,
                read: Read::Waiting,
                rows: Vec::new(),
                installing: false,
                installed: false,
            });
        }
        hosts
    }

    /// The folders the window shows on this computer, whose repositories
    /// every host should have.
    fn host_setup_roots(&self) -> Vec<String> {
        let mut roots: Vec<String> = Vec::new();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if Machine::of(&endpoint.connection.target) != Some(Machine::Local) {
                continue;
            }
            let sessions = self.sessions(index);
            for workspace in sessions.each().flat_map(|session| &session.workspaces) {
                if !workspace.cwd.is_empty() && !roots.contains(&workspace.cwd) {
                    roots.push(workspace.cwd.clone());
                }
            }
        }
        roots
    }

    /// Opens a tab running `agent`'s sign-in on the host `endpoint`, in a
    /// workspace this app keeps there, and shows it in this window, brought
    /// to the front. Whether the tab started.
    pub(crate) fn open_host_sign_in(
        &mut self,
        endpoint: &str,
        label: &str,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(host_scope) = (self.endpoints.iter())
            .find(|known| known.id == endpoint)
            .map(scope)
        else {
            return false;
        };
        let kept = (self.core_terminals.session_of(&host_scope))
            .and_then(|session| session.workspaces.first())
            .map(|workspace| workspace.id.clone());
        let workspace = match kept {
            Some(workspace) => workspace,
            None => {
                let name = fl!("host-setup-workspace");
                match self.keep_workspace_in(&host_scope, Some(&name), None, cx) {
                    Some(workspace) => workspace,
                    None => return false,
                }
            }
        };
        if self.menu.page.is_some() {
            self.dismiss_menu(window, cx);
        }
        if !self.navigate_endpoint(endpoint, NavigationTarget::Workspace(&workspace), cx) {
            return false;
        }
        let spawn = Spawn {
            argv: super::install::sign_in_argv(agent),
            cwd: None,
            env: Vec::new(),
            labels: Default::default(),
            name: Some(agent.label().to_owned()),
        };
        let purpose = Purpose::Tab {
            focus: true,
            group: None,
            scope: host_scope,
            workspace,
        };
        if !self.start_core_program(purpose, spawn, cx) {
            return false;
        }
        window.activate_window();
        self.show_flash(
            Flash::hint(fl!(
                "host-setup-sign-in-opened",
                agent = agent.label(),
                host = label
            )),
            cx,
        );
        cx.notify();
        true
    }
}
