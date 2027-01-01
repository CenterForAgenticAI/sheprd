// i18n: migrated
//! The sidebar host header's context menu. Saved SSH devices and cloud devices
//! have this one, each with the actions its kind supports; a WSL
//! distribution's offers its settings, mute, and removal (see `wsl`). Local is always
//! present, so it offers only its grouping, settings, and mute, and an explicit socket is
//! not in the catalog.
use super::setup;
use crate::i18n::fl;
use crate::window::update_here::UpdateHere as _;
use crate::{
    SheprdWindow,
    config::{Config, KeybindingSource},
    github::Account,
    menu::Page,
    search_input::SearchInput,
};
#[cfg(feature = "cloud")]
use actions::CLOUD_ACTIONS;
use actions::{Action, LOCAL_ACTIONS, LOCAL_ACTIONS_WITH_REMOTES, SSH_ACTIONS, WSL_ACTIONS};
pub(crate) use app::HostApp;
use gpui::{prelude::*, *};
use sheprd_client::ConnectTarget;

/// The saved entry the menu acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Saved {
    /// This computer's daemon, which is not in any catalog.
    Local,
    /// A catalog profile, which the `herdr machine` commands name.
    Ssh { profile: String },
    /// A distribution in the GUI's WSL list, which the device ID names.
    Wsl,
    /// A machine in the GUI's cloud device list, keyed by its provider's ID.
    #[cfg(feature = "cloud")]
    Cloud {
        provider: crate::cloud::CloudProvider,
        id: String,
    },
}

/// Which control holds keyboard focus on `Page::Host`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Focus {
    /// The header power switch (only reachable when `can_pause()`).
    Pause,
    /// An action row in `actions()`, by index.
    Action(usize),
}

pub(crate) struct HostMenu {
    /// The endpoint, as the window and its account slots key it.
    id: String,
    saved: Saved,
    label: String,
    /// What the device is reached by: the SSH target, or the cloud machine's
    /// name. An empty new name falls back to it.
    target: String,
    session: String,
    selected: Option<Focus>,
    /// Also delete the device's own GitHub sign-in. Offered only when it has
    /// one, since its account panel disappears with the device.
    forget_github: bool,
    /// Delete a cloud device's machine at its provider, with everything it
    /// bills for, before forgetting it: what Remove does for a provider that
    /// can unless Remove from Sheprd only is chosen, since a forgotten machine
    /// keeps billing.
    #[cfg(feature = "cloud")]
    destroy: bool,
    /// What the machine holds that is pushed nowhere, looked for when the
    /// Remove page opens on a device its provider can delete.
    #[cfg(feature = "cloud")]
    unsynced: destroy::Unsynced,
    /// The new name while renaming, or the port to forward.
    input: Option<Entity<SearchInput>>,
    renaming: bool,
    error: Option<String>,
    /// The terminal theme picker, while it is the page shown.
    theme: Option<theme::DeviceThemePicker>,
    /// The tag picker, while it is the page shown.
    tags: Option<tags::TagPicker>,
    /// The transport route picker, while it is the page shown.
    route_picker: Option<routes::DeviceRoutePicker>,
    /// Additional catalog profiles merged into this host (removed alongside it).
    merged_profiles: Vec<crate::endpoint::routes::MergedProfile>,
    /// Whether any saved remote device can be paused, so Local's menu offers
    /// Pause all but local.
    has_pausable_remotes: bool,
}

impl HostMenu {
    fn actions(&self) -> &'static [(Action, &'static str)] {
        match self.saved {
            Saved::Local if self.has_pausable_remotes => LOCAL_ACTIONS_WITH_REMOTES,
            Saved::Local => LOCAL_ACTIONS,
            Saved::Ssh { .. } => SSH_ACTIONS,
            Saved::Wsl => WSL_ACTIONS,
            #[cfg(feature = "cloud")]
            Saved::Cloud { .. } => CLOUD_ACTIONS,
        }
    }

    /// Whether the device can be paused via the header power switch.
    pub(super) fn can_pause(&self) -> bool {
        !matches!(self.saved, Saved::Local | Saved::Wsl)
    }

    fn step_focus(&mut self, forward: bool, via_tab: bool) {
        let count = self.actions().len();
        let pause = self.can_pause();
        self.selected = Some(match (self.selected, forward, via_tab) {
            // Arrow keys from unselected start on the action list so Down
            // opens the first row and Up jumps to the last row.
            (None, true, false) => Focus::Action(0),
            (None, false, false) => Focus::Action(count - 1),
            // Tab from unselected lands on the header power switch first.
            (None, true, true) if pause => Focus::Pause,
            (None, true, true) => Focus::Action(0),
            (None, false, true) => Focus::Action(count - 1),
            // Moving from the header power switch enters the action list.
            (Some(Focus::Pause), true, _) => Focus::Action(0),
            (Some(Focus::Pause), false, _) => Focus::Action(count - 1),
            // Stepping inside the action list wraps through Pause when present.
            (Some(Focus::Action(0)), false, _) if pause => Focus::Pause,
            (Some(Focus::Action(0)), false, _) => Focus::Action(count - 1),
            (Some(Focus::Action(i)), false, _) => Focus::Action(i - 1),
            (Some(Focus::Action(i)), true, _) if i + 1 == count && pause => Focus::Pause,
            (Some(Focus::Action(i)), true, _) if i + 1 == count => Focus::Action(0),
            (Some(Focus::Action(i)), true, _) => Focus::Action(i + 1),
        });
    }

    fn selected_action(&self) -> Option<Action> {
        match self.selected? {
            Focus::Pause if self.can_pause() => Some(Action::Pause),
            Focus::Pause => None,
            Focus::Action(index) => self.actions().get(index).map(|&(action, _)| action),
        }
    }

    /// The catalog profile `[devices.<profile>]` settings are keyed by; a
    /// cloud device has none.
    fn profile(&self) -> Option<&str> {
        match &self.saved {
            Saved::Ssh { profile } => Some(profile),
            Saved::Local | Saved::Wsl => None,
            #[cfg(feature = "cloud")]
            Saved::Cloud { .. } => None,
        }
    }

    /// The SSH target port forwards are keyed by; a cloud device has none.
    fn ssh_target(&self) -> Option<&str> {
        matches!(self.saved, Saved::Ssh { .. }).then_some(self.target.as_str())
    }
}

impl SheprdWindow {
    pub(crate) fn open_host_menu(
        &mut self,
        id: &str,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(category = "device_remove", id, "Opening host menu");
        // A device already being removed has nothing left to offer.
        if self.menu.removing_devices.contains(id) {
            tracing::info!(
                category = "device_remove",
                id,
                "Host menu refused: the device is still being removed"
            );
            return;
        }
        let Some(endpoint) = self.endpoints.iter().find(|endpoint| endpoint.id == id) else {
            tracing::info!(
                category = "device_remove",
                id,
                "Host menu refused: no such device"
            );
            return;
        };
        // The saved entry, not the live target: removal claims and names the
        // profile, whichever session the list has attached the device to.
        let (saved, target, session) = match endpoint.saved_target() {
            _ if endpoint.id == crate::endpoint::LOCAL => (Saved::Local, "", ""),
            ConnectTarget::Ssh { target, session } => {
                // The CLI edits the default catalog, the one device setup also uses.
                if let Some(reason) = self.device_setup_unavailable() {
                    tracing::info!(
                        category = "device_remove",
                        id,
                        ?reason,
                        "Host menu unavailable"
                    );
                    return;
                }
                let Some(profile) = crate::endpoint::saved_profile_id(&endpoint.id) else {
                    tracing::info!(
                        category = "device_remove",
                        id,
                        "Host menu refused: the device has no saved profile"
                    );
                    return;
                };
                (
                    Saved::Ssh {
                        profile: profile.to_owned(),
                    },
                    target.as_str(),
                    session.as_str(),
                )
            }
            ConnectTarget::Wsl { distro, session }
                if endpoint.id.starts_with(crate::endpoint::WSL_PREFIX)
                    && self.device_setup_unavailable().is_none() =>
            {
                (Saved::Wsl, distro.as_str(), session.as_str())
            }
            #[cfg(feature = "cloud")]
            ConnectTarget::Cloud {
                provider,
                id: machine_id,
                machine,
                session,
                ..
            } => (
                Saved::Cloud {
                    provider: *provider,
                    id: machine_id.clone(),
                },
                machine.as_str(),
                session.as_str(),
            ),
            _ => {
                tracing::info!(
                    category = "device_remove",
                    id,
                    "Host menu refused: the device is not Local or a saved device"
                );
                return;
            }
        };
        let merged_profiles = endpoint
            .routes
            .as_ref()
            .map(|routes| routes.merged_profiles.clone())
            .unwrap_or_default();
        let is_ssh = matches!(saved, Saved::Ssh { .. });
        let has_pausable_remotes =
            matches!(saved, Saved::Local) && self.remote_devices_paused().is_some();
        let menu = HostMenu {
            id: endpoint.id.clone(),
            saved,
            label: endpoint.label.clone(),
            target: target.to_owned(),
            session: session.to_owned(),
            selected: None,
            forget_github: true,
            #[cfg(feature = "cloud")]
            destroy: true,
            #[cfg(feature = "cloud")]
            unsynced: destroy::Unsynced::default(),
            input: None,
            renaming: false,
            error: None,
            theme: None,
            tags: None,
            route_picker: None,
            merged_profiles,
            has_pausable_remotes,
        };
        if !self.open_menu(window, cx) {
            tracing::info!(
                category = "device_remove",
                id,
                "Host menu refused: menu did not open"
            );
            return;
        }
        self.menu.anchor = anchor;
        self.menu.page = Some(Page::Host);
        self.menu.host = Some(menu);
        if is_ssh {
            self.probe_host_routes(id, false);
            self.check_host_app(id, cx);
        }
    }

    /// Whether the device has a GitHub sign-in of its own saved on this computer.
    fn host_has_github(&self, id: &str) -> bool {
        self.menu
            .github_hosts
            .get(id)
            .is_some_and(|auth| auth.can_sign_out())
    }

    fn activate_host_menu(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!(
            category = "device_remove",
            ?action,
            id = self.menu.host.as_ref().map(|host| host.id.as_str()),
            "Host menu action"
        );
        match action {
            Action::Rename => {
                let Some(host) = &self.menu.host else {
                    return;
                };
                let (label, target) = (host.label.clone(), host.target.clone());
                let input = cx.new(SearchInput::new);
                input.update(cx, |input, cx| {
                    input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
                    // An empty name falls back to the target, as when adding.
                    input.set_placeholder(&target, cx);
                    input.set_text_selected(&label, cx);
                    window.focus(&input.focus, cx);
                });
                if let Some(host) = &mut self.menu.host {
                    host.input = Some(input);
                    host.error = None;
                }
                self.menu.page = Some(Page::RenameDevice);
            }
            Action::Route => self.open_device_routes(cx),
            Action::App => {
                if let Some(id) = self.menu.host.as_ref().map(|host| host.id.clone()) {
                    self.start_host_app(&id, cx);
                }
            }
            Action::Mute => {
                if let Some(id) = self.menu.host.as_ref().map(|host| host.id.clone()) {
                    let muted = crate::notification_mutes::Mutes::of(cx)
                        .is_some_and(|mutes| mutes.host(&id));
                    self.set_host_muted(&id, !muted, cx);
                }
            }
            Action::Pause => {
                if let Some(id) = self.menu.host.as_ref().map(|host| host.id.clone()) {
                    let paused = self.device_paused(&id);
                    self.set_device_paused(&id, !paused, cx);
                }
            }
            Action::PauseOthers => {
                self.toggle_remote_devices_paused(cx);
            }
            Action::ServerKeybindings => self.toggle_server_keybindings(cx),
            Action::InstallCore => {
                let Some(id) = self.menu.host.as_ref().map(|host| host.id.clone()) else {
                    return;
                };
                self.dismiss_menu(window, cx);
                self.install_core_on(&id, cx);
                return;
            }
            Action::Theme => self.open_device_theme(window, cx),
            Action::Settings => {
                let place = self
                    .menu
                    .host
                    .as_ref()
                    .and_then(|host| self.settings_place(&host.id));
                self.dismiss_menu(window, cx);
                if let Some(place) = place {
                    crate::settings_window::open_place(cx.entity().downgrade(), place, cx);
                }
                return;
            }
            Action::Tags(mode) => self.open_device_tags(mode, window, cx),
            #[cfg(feature = "cloud")]
            Action::ProviderSettings => {
                if let Some(HostMenu {
                    saved: Saved::Cloud { provider, .. },
                    ..
                }) = self.menu.host
                {
                    self.open_provider_settings(provider, window, cx);
                }
                return;
            }
            #[cfg(feature = "cloud")]
            Action::RunSetup => {
                let Some(id) = self.menu.host.as_ref().map(|host| host.id.clone()) else {
                    return;
                };
                self.dismiss_menu(window, cx);
                if let Err(error) = self.rerun_cloud_setup(&id, cx) {
                    self.show_flash(crate::window::Flash::warning(error.to_string()), cx);
                }
                return;
            }
            #[cfg(unix)]
            Action::ForwardPort => {
                let input = cx.new(SearchInput::new);
                input.update(cx, |input, cx| {
                    input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
                    input.set_placeholder("3000", cx);
                    window.focus(&input.focus, cx);
                });
                if let Some(host) = &mut self.menu.host {
                    host.input = Some(input);
                    host.error = None;
                }
                self.menu.page = Some(Page::ForwardPort);
            }
            Action::Remove if matches!(&self.menu.host, Some(host) if host.saved == Saved::Wsl) => {
                if let Some(host) = self.menu.host.take() {
                    self.ask_remove_wsl(host.target);
                }
            }
            Action::Remove => {
                self.menu.page = Some(Page::RemoveDevice);
                #[cfg(feature = "cloud")]
                self.check_unsynced(cx);
            }
        }
        cx.notify();
    }

    /// Whose settings the endpoint `id` has: this computer's, or its host's.
    pub(crate) fn settings_place(&self, id: &str) -> Option<crate::settings_window::Place> {
        let endpoint = self.endpoints.iter().find(|endpoint| endpoint.id == id)?;
        if endpoint.connection.target.is_remote() {
            crate::settings_window::endpoint_place(endpoint)
        } else {
            Some(crate::settings_window::Place::Here)
        }
    }

    /// Saves the other choice. The reload that follows the save applies it, in
    /// every window, so a save that could not start changes nothing.
    fn toggle_server_keybindings(&mut self, cx: &mut Context<Self>) {
        let Some(HostMenu {
            id,
            saved: Saved::Ssh { profile },
            ..
        }) = &self.menu.host
        else {
            return;
        };
        let profile = profile.clone();
        let source = match self.config.keybinding_source(id) {
            KeybindingSource::Local => KeybindingSource::Server,
            KeybindingSource::Server => KeybindingSource::Local,
        };
        self.save_preference(
            move || Config::save_device_keybindings(&profile, source),
            cx,
        );
    }

    /// Rename in the background and close once the catalog has the new name;
    /// the sidebar and picker pick it up from there.
    fn submit_rename_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = &mut self.menu.host else {
            return;
        };
        let Some(input) = &host.input else {
            return;
        };
        if host.renaming || input.read(cx).is_composing() {
            return;
        }
        let label = match setup::device_label(input.read(cx).text(), &host.target) {
            Ok(label) => label,
            Err(error) => {
                host.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let (id, saved) = (host.id.clone(), host.saved.clone());
        host.renaming = true;
        host.error = None;
        let background = cx
            .background_executor()
            .spawn(async move { rename(&saved, &label) });
        cx.spawn_in(window, async move |this, cx| {
            let result = background.await;
            let _ = this.update_here(cx, |this, window, cx| {
                // The menu may have closed or moved to another device meanwhile.
                let Some(host) = this
                    .menu
                    .host
                    .as_mut()
                    .filter(|host| host.id == id && host.renaming)
                else {
                    return;
                };
                host.renaming = false;
                match result {
                    Ok(()) => this.dismiss_menu(window, cx),
                    Err(error) => {
                        host.error = Some(error.to_string());
                        if let Some(input) = &host.input {
                            window.focus(&input.read(cx).focus.clone(), cx);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Close the confirmation at once and remove in the background. Until the
    /// catalog drops the device, its sidebar header pulses the way a worktree
    /// row does while it is removed; a failure is reported in the status bar.
    fn confirm_remove_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "cloud")]
        if self
            .menu
            .host
            .as_ref()
            .is_some_and(HostMenu::awaiting_check)
        {
            return;
        }
        let Some(host) = self.menu.host.take() else {
            tracing::warn!(
                category = "device_remove",
                "Remove confirmed without a host menu"
            );
            return;
        };
        let forget = host.forget_github && self.host_has_github(&host.id);
        #[cfg(feature = "cloud")]
        let deletion = host.deletion().filter(|_| host.destroy);
        let store = self.menu.github_hosts.get(&host.id).map_or_else(
            || crate::github::select_store(&self.config.github),
            |auth| auth.store(),
        );
        let HostMenu {
            id,
            saved,
            label,
            target,
            session,
            merged_profiles,
            ..
        } = host;
        tracing::info!(category = "device_remove", id, "Removing device");
        // The outer result is the removal itself; the inner one, the GitHub
        // credential that only matters once the device is gone.
        let background = cx.background_executor().spawn(async move {
            match saved {
                // Offers no Remove, or confirms it on a page of its own.
                Saved::Local | Saved::Wsl => Ok(Ok(())),
                Saved::Ssh { profile } => {
                    let _claim = setup::claim_saved(&target, &session)?;
                    setup::remove(&profile)?;
                    let mut first_error = None;
                    for merged in &merged_profiles {
                        if let Err(error) = setup::remove(&merged.id)
                            && first_error.is_none()
                        {
                            first_error = Some(error);
                        }
                    }
                    if let Some(error) = first_error {
                        return Err(error);
                    }
                    Ok::<_, crate::Error>(match Account::host(&profile).filter(|_| forget) {
                        Some(account) => crate::github::forget(store, &account).map_err(Into::into),
                        None => Ok(()),
                    })
                }
                // The machine itself is left as it is at the provider, unless
                // it was asked to go too: then it goes first, and a failure
                // keeps the device listed rather than billing unseen.
                #[cfg(feature = "cloud")]
                Saved::Cloud { provider, id } => {
                    if let Some(deletion) = deletion {
                        (deletion.run)(&id)?;
                        return Ok(Ok(()));
                    }
                    #[cfg(feature = "azure")]
                    if provider == sheprd_client::CloudProvider::Azure {
                        crate::azure::forget_activity(&id);
                    }
                    crate::cloud::remove(provider, &id)?;
                    Ok(Ok(()))
                }
            }
        });
        self.menu.removing_devices.insert(id.clone());
        self.dismiss_menu(window, cx);
        Self::follow_removal(cx.entity().downgrade(), background, id, label, forget, cx);
    }

    /// Applies a removal's result. Its mute goes first, from the app: the
    /// window that started the removal may have closed by the time it ends.
    fn follow_removal(
        this: WeakEntity<Self>,
        background: Task<crate::Result<crate::Result<()>>>,
        id: String,
        label: String,
        forget: bool,
        cx: &mut App,
    ) {
        cx.spawn(async move |cx| {
            let result = background.await;
            if result.is_ok() {
                cx.update(|cx| crate::notification_mutes::Mutes::forget_host(cx, &id));
            }
            let _ = this.update(cx, |this, cx| {
                this.device_removed(&id, &label, forget, result, cx)
            });
        })
        .detach();
    }

    fn device_removed(
        &mut self,
        id: &str,
        label: &str,
        forget: bool,
        result: crate::Result<crate::Result<()>>,
        cx: &mut Context<Self>,
    ) {
        match &result {
            Ok(_) => tracing::info!(
                category = "device_remove",
                id,
                "Device removed; waiting for the catalog to drop it"
            ),
            Err(_) => tracing::warn!(category = "device_remove", id, "Device removal failed"),
        }
        match result {
            Err(error) => {
                self.menu.removing_devices.remove(id);
                self.local_error = Some(fl!(
                    "host-menu-remove-failed",
                    device = label,
                    error = error.to_string(),
                ));
            }
            // The catalog watcher drops the device, and a filter or selection
            // on it falls back to Local, as for any removal. The header keeps
            // pulsing until then; `prune_device_removals` clears the mark.
            Ok(forgotten) => {
                if forget {
                    self.menu.github_hosts.remove(id);
                }
                tracing::info!(
                    category = "device_remove",
                    id,
                    forget,
                    github_deleted = forgotten.is_ok(),
                    "GitHub sign-in cleanup"
                );
                if let Err(error) = forgotten {
                    self.local_error = Some(fl!(
                        "host-menu-github-left",
                        device = label,
                        error = error.to_string(),
                    ));
                }
            }
        }
        cx.notify();
    }

    /// Forget removal marks for devices the catalog no longer lists.
    pub(crate) fn prune_device_removals(&mut self) {
        let endpoints = &self.endpoints;
        self.menu.removing_devices.retain(|id| {
            let listed = endpoints.iter().any(|endpoint| &endpoint.id == id);
            if !listed {
                tracing::info!(category = "device_remove", id, "Catalog dropped the device");
            }
            listed
        });
    }

    pub(in crate::menu) fn host_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &mut self.menu.host else {
            return;
        };
        let key = event.keystroke.key.as_str();
        // The name and port fields own typing and composition; only their
        // submit and cancel keys belong to the menu.
        if matches!(self.menu.page, Some(Page::RenameDevice | Page::ForwardPort))
            && !host.renaming
            && (host
                .input
                .as_ref()
                .is_some_and(|input| input.read(cx).is_composing())
                || !matches!(key, "escape" | "enter"))
        {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        let modifiers = event.keystroke.modifiers;
        match key {
            "escape" => {
                tracing::info!(category = "device_remove", page = ?self.menu.page, "Host menu dismissed");
                self.dismiss_menu(window, cx)
            }
            "enter" if self.menu.page == Some(Page::RenameDevice) => {
                self.submit_rename_device(window, cx)
            }
            "enter" if self.menu.page == Some(Page::ForwardPort) => {
                self.submit_forward_port(window, cx)
            }
            "enter" if self.menu.page == Some(Page::RemoveDevice) => {
                self.confirm_remove_device(window, cx)
            }
            "space" if self.menu.page == Some(Page::RemoveDevice) => {
                host.forget_github = !host.forget_github;
                cx.notify();
            }
            key @ ("up" | "down") if self.menu.page == Some(Page::Host) => {
                host.step_focus(key == "down", false);
                cx.notify();
            }
            "tab"
                if self.menu.page == Some(Page::Host)
                    && !modifiers.control
                    && !modifiers.platform
                    && !modifiers.alt =>
            {
                host.step_focus(!modifiers.shift, true);
                cx.notify();
            }
            "enter" if self.menu.page == Some(Page::Host) => {
                if let Some(action) = host.selected_action() {
                    self.activate_host_menu(action, window, cx);
                }
            }
            "space" if self.menu.page == Some(Page::Host) => {
                if let Some(action) = host
                    .selected_action()
                    .filter(|action| *action == Action::Pause || action.is_toggle())
                {
                    self.activate_host_menu(action, window, cx);
                }
            }
            _ => {}
        }
    }
}

/// Rename the saved entry: through `herdr machine rename` for an SSH profile,
/// in the GUI's own list for a cloud device. Blocks; run on a worker.
fn rename(saved: &Saved, label: &str) -> crate::Result<()> {
    match saved {
        // Neither offers Rename.
        Saved::Local | Saved::Wsl => Ok(()),
        Saved::Ssh { profile } => setup::rename(profile, label),
        #[cfg(feature = "cloud")]
        Saved::Cloud { provider, id } => Ok(crate::cloud::rename(*provider, id, label)?),
    }
}

/// What removal does, as the confirmation says it: an SSH device leaves its
/// host's Herdr running, a cloud device leaves its machine at the provider.
fn removal_note(host: &HostMenu) -> String {
    #[cfg(feature = "cloud")]
    if let Some(note) = destroy::removal_note(host) {
        return note;
    }
    match host.saved {
        // A distribution has a confirmation of its own.
        Saved::Local | Saved::Wsl => String::new(),
        Saved::Ssh { .. } => fl!(
            "host-menu-remove-ssh-note",
            device = host.label.as_str(),
            target = host.target.as_str(),
            session = host.session.as_str(),
        ),
        #[cfg(feature = "cloud")]
        Saved::Cloud { provider, .. } => fl!(
            "host-menu-remove-cloud-note",
            device = host.label.as_str(),
            target = host.target.as_str(),
            provider = crate::cloud::name(provider),
            machine = crate::cloud::noun(provider),
        ),
    }
}

#[cfg(feature = "cloud")]
mod destroy;
#[cfg(feature = "cloud")]
use destroy::remove_label;
mod actions;
mod app;
mod forwards;
mod rename;
mod routes;
mod tags;
mod theme;
mod view;

#[cfg(not(feature = "cloud"))]
impl SheprdWindow {
    fn remove_only_button(&self, _: &HostMenu, _: &mut Context<Self>) -> Option<Div> {
        None
    }

    fn unsynced_note(&self, _: &HostMenu) -> Option<Div> {
        None
    }
}

#[cfg(not(feature = "cloud"))]
fn remove_label(_: &HostMenu) -> String {
    fl!("host-menu-remove-submit")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
