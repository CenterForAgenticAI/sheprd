//! The window's side: which machines are read and when, the pill a header
//! shows, and the confirmed install.

use super::{Dialog, Error, HostUpdate, Install, Pill, fetch};
use crate::{
    SheprdWindow,
    automations::{Machine, Wanted},
    endpoint::Endpoint,
    menu::Page,
    teleport::Host,
};
use gpui::{Context, Window};
use std::time::Instant;

#[cfg(test)]
mod tests;

impl SheprdWindow {
    /// Called on each tick: follows the machines the window reaches, and
    /// reads those that are due.
    pub(crate) fn poll_remote_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.remote_update_hosts();
        let (changed, dropped) = self.remote_updates.sync(wanted);
        for id in dropped {
            super::batch::finish_in_flight(id, cx);
        }
        if changed {
            if self.remote_updates.dialog.is_none() && self.menu.page == Some(Page::RemoteUpdate) {
                self.dismiss_menu(window, cx);
            }
            cx.notify();
        }
        let watching = self.update_window.showing_hosts();
        let now = Instant::now();
        // Bound status probes, including disconnected machines listed on demand.
        let running = self
            .remote_updates
            .hosts
            .iter()
            .filter(|h| h.task.is_some())
            .count();
        let mut due: Vec<_> = self
            .remote_updates
            .hosts
            .iter()
            .filter(|host| host.due_in_view(now, watching))
            .map(|host| (host.last, host.machine.clone()))
            .collect();
        // A slow connection must not keep winning the next slot.
        due.sort_by_key(|(last, _)| *last);
        for (_, machine) in due.into_iter().take(8usize.saturating_sub(running)) {
            self.read_remote_update(&machine, cx);
        }
        self.prompt_remote_passwords(window, cx);
    }

    fn remote_update_hosts(&self) -> Vec<Wanted> {
        let mut wanted: Vec<Wanted> = self
            .automation_hosts()
            .into_iter()
            .filter(|wanted| !wanted.machine.is_local())
            .collect();
        // Also track Herdr 2-only connected remote hosts, and keep already
        // confirmed updates through temporary terminal disconnects; stop
        // tracking a machine once all its endpoints are removed or disabled.
        for endpoint in self.endpoints.iter().filter(|endpoint| endpoint.enabled) {
            let Some(machine) =
                Machine::of(&endpoint.connection.target).filter(|machine| !machine.is_local())
            else {
                continue;
            };
            if wanted.iter().any(|host| host.machine == machine) {
                continue;
            }
            let core = crate::core_terminals::Host::Remote(crate::browser::scope(endpoint));
            let core_connected = self.core_terminals.is_connected(&core);
            let installing = self
                .remote_updates
                .host(&machine)
                .is_some_and(|host| host.install.is_some());
            if !core_connected && !installing && !self.update_window.showing_hosts() {
                continue;
            }
            let Ok(host) = Host::new(&endpoint.connection.target) else {
                continue;
            };
            wanted.push(Wanted {
                machine,
                label: endpoint.label.clone(),
                endpoint: Some(endpoint.id.clone()),
                host,
            });
        }
        wanted
    }

    /// Refresh even when the cached response would normally last for hours.
    pub(crate) fn refresh_remote_updates(&mut self, cx: &mut Context<Self>) {
        let wanted = self.remote_update_hosts();
        let (_, dropped) = self.remote_updates.sync(wanted);
        for id in dropped {
            super::batch::finish_in_flight(id, cx);
        }
        for host in &mut self.remote_updates.hosts {
            if host.task.is_none() && !host.following() {
                host.last = None;
            }
        }
        cx.notify();
    }

    fn read_remote_update(&mut self, machine: &Machine, cx: &mut Context<Self>) {
        let cancelled = self.remote_updates.cancelled.clone();
        let Some(host) = self.remote_updates.host_mut(machine) else {
            return;
        };
        host.last = Some(Instant::now());
        let script_host = host.host.clone();
        let work = cx
            .background_executor()
            .spawn(async move { fetch::run(&script_host, fetch::STATUS, &cancelled) });
        let machine = machine.clone();
        host.task = Some(cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(host) = this.remote_updates.host_mut(&machine) {
                    host.take(read, Instant::now());
                    cx.notify();
                }
            });
        }));
    }

    /// The pill for `endpoint`'s header, when its machine has something to
    /// say about updating.
    pub(crate) fn remote_update_pill(&self, endpoint: &Endpoint) -> Option<(Machine, Pill)> {
        let machine = Machine::of(&endpoint.connection.target).filter(|m| !m.is_local())?;
        let pill = self.remote_updates.host(&machine)?.pill()?;
        Some((machine, pill))
    }

    /// The release `endpoint`'s machine offers, for `host list`.
    pub(crate) fn remote_update_offer(&self, endpoint: &Endpoint) -> Option<String> {
        match self.remote_update_pill(endpoint)? {
            (_, Pill::Offered { latest, .. }) => Some(latest.unwrap_or_else(|| "newer".into())),
            _ => None,
        }
    }

    /// Opens the confirmation for `machine`, unless another page holds
    /// the window. Whether it opened.
    pub(crate) fn ask_remote_update(
        &mut self,
        machine: &Machine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .remote_updates
            .host(machine)
            .is_some_and(|host| matches!(host.pill(), Some(Pill::Password { .. })))
        {
            return self.ask_remote_password(machine, window, cx);
        }
        if self.remote_updates.host(machine).is_none()
            || self.menu.page.is_some()
            || !self.open_menu(window, cx)
        {
            return false;
        }
        self.remote_updates.dialog = Some(Dialog::One(machine.clone()));
        self.menu.page = Some(Page::RemoteUpdate);
        true
    }

    /// The user confirmed: asks the machine's (or batch's) Sheprd to update,
    /// then follows each until it runs the new release.
    pub(in crate::remote_update) fn confirm_remote_update(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = self.remote_updates.dialog.take();
        self.dismiss_menu(window, cx);
        match dialog {
            Some(Dialog::One(machine)) => {
                if self.start_remote_update(&machine, cx) {
                    self.show_host_updates(cx);
                }
            }
            Some(Dialog::All(batch)) => {
                self.start_batch_remote_update(batch, cx);
                self.show_host_updates(cx);
            }
            Some(Dialog::Password(_)) | None => {}
        }
    }

    /// Starts `update install --confirmed` on `machine` if tracked and not
    /// already running. Returns whether the request was dispatched.
    pub(super) fn start_remote_update(
        &mut self,
        machine: &Machine,
        cx: &mut Context<Self>,
    ) -> bool {
        let cancelled = self.remote_updates.cancelled.clone();
        let (from, script_host) = {
            let Some(host) = self.remote_updates.host(machine) else {
                return false;
            };
            if !host.startable() {
                return false;
            }
            (
                host.remote().and_then(|remote| remote.current.clone()),
                host.host.clone(),
            )
        };
        let request_id = super::batch::begin_in_flight(cx);
        let work = cx
            .background_executor()
            .spawn(async move { fetch::run(&script_host, fetch::INSTALL, &cancelled) });
        let this = cx.entity().downgrade();
        let followed = machine.clone();
        // Spawn on App so closing this window still clears the app-wide
        // in-flight counter once the cancelled SSH command exits.
        let app: &mut gpui::App = cx;
        app.spawn(async move |cx| {
            let answer = work.await;
            let updated = this.update(cx, |this, cx| {
                this.remote_update_requested(&followed, request_id, answer, cx);
                cx.notify();
            });
            if updated.is_err() {
                cx.update(|cx| super::batch::finish_in_flight(request_id, cx));
            }
        })
        .detach();
        let mut install = Install::new(from, Instant::now());
        install.request_id = Some(request_id);
        install.task = Some(gpui::Task::ready(()));
        if let Some(host) = self.remote_updates.host_mut(machine) {
            // A refresh started before this click must not settle the new request.
            host.task = None;
            host.install = Some(install);
        }
        cx.notify();
        true
    }

    /// What the install request answered: the updater's state, which the
    /// following reads take on from, or why the machine refused. Always
    /// finishes `request_id` even if the host was dropped, settled by a
    /// status read, or started a newer request, and mutates the host only
    /// when its current install still matches `request_id`.
    fn remote_update_requested(
        &mut self,
        machine: &Machine,
        request_id: u64,
        answer: Result<super::Remote, Error>,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = self.remote_updates.host_mut(machine)
            && let Some(install) = host.install.as_mut()
            && install.request_id == Some(request_id)
        {
            install.task = None;
            install.request_id = None;
            match answer {
                Ok(remote) => {
                    let now = Instant::now();
                    host.read = Some(Ok(remote));
                    host.read_at = Some(now);
                    // Read again soon, not a whole interval after the last read.
                    host.last = Some(now);
                }
                Err(error) => install.failed = Some(std::sync::Arc::new(error)),
            }
        }
        super::batch::finish_in_flight(request_id, cx);
    }

    /// Forgets a failed update, so the pill offers the release again.
    pub(in crate::remote_update) fn dismiss_remote_update_failure(&mut self, machine: &Machine) {
        if let Some(host) = self.remote_updates.host_mut(machine)
            && host
                .install
                .as_ref()
                .is_some_and(|install| install.failed.is_some())
        {
            host.install = None;
            host.last = None;
        }
    }
}

impl HostUpdate {
    /// Whether the dialog may start an update: nothing is running.
    pub(in crate::remote_update) fn startable(&self) -> bool {
        self.install
            .as_ref()
            .is_none_or(|install| install.failed.is_some())
            && !self.remote().is_some_and(|remote| remote.phase.busy())
    }
}
