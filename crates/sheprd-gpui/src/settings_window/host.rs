//! Settings for another host: the same pages over that host's own files.
//!
//! A window shows one place at a time, this computer or a host, each with a
//! [`SettingsWindow`] of its own, so nothing read from one is ever saved to
//! the other. Changing place replaces the window's root once the old one has
//! saved. A host's window edits a private copy ([`mirror::Mirror`]) and sends
//! each change on, so controls answer at once however far away the host is.
// i18n: migrated
mod mirror;

use super::{
    Loaded, Pane, Section, SettingsWindow,
    inputs::DropdownField,
    themes::{Choice, Scope, ThemeIntent},
    ui,
};
use crate::{
    SheprdWindow,
    config::{FontConfig, Theme},
    i18n::{Localize, fl},
};
use gpui::{prelude::*, *};
#[cfg(test)]
pub(super) use mirror::HostIo;
#[cfg(not(test))]
use mirror::HostIo;
use mirror::Mirror;
use sheprd_client::RemoteHost;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Whose settings a window shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    #[default]
    Here,
    Host(HostPlace),
}

/// A host, with the name its sidebar header shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HostPlace {
    pub(crate) host: RemoteHost,
    pub(crate) label: String,
}

impl Place {
    /// The same place, whatever the host is called now.
    pub(super) fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Here, Self::Here) => true,
            (Self::Host(one), Self::Host(other)) => one.host == other.host,
            _ => false,
        }
    }
}

enum State {
    Loading,
    Ready(Arc<Mirror>),
    /// Display text of why the host's settings could not be read.
    Failed(String),
}

/// Swaps how hosts are reached, for tests that open one.
#[cfg(test)]
pub(super) struct TestIo(pub(super) HostIo);
#[cfg(test)]
impl Global for TestIo {}

pub(super) struct HostSettings {
    place: HostPlace,
    state: State,
    io: HostIo,
    /// The window's own font: pages show the host's, which this computer may
    /// not have.
    ui: FontConfig,
    /// A change is on its way to the host.
    pushing: bool,
    /// Something was saved since that push read the copy.
    push_again: bool,
    /// Display text of why the last push failed, until the copy was put back.
    failure: Option<String>,
    cancel: Arc<AtomicBool>,
}

impl Drop for HostSettings {
    /// Stops a first read nobody waits for.
    fn drop(&mut self) {
        // Once read, only a write may still run, which quitting waits for.
        if !matches!(self.state, State::Ready(_)) {
            self.cancel.store(true, Ordering::Release);
        }
    }
}

impl HostSettings {
    pub(super) fn new(place: HostPlace, ui: FontConfig, _cx: &App) -> Self {
        let io = HostIo::of(&place.host);
        #[cfg(test)]
        let io = _cx.try_global::<TestIo>().map_or(io, |io| io.0.clone());
        Self {
            place,
            state: State::Loading,
            io,
            ui,
            pushing: false,
            push_again: false,
            failure: None,
            cancel: Arc::default(),
        }
    }

    /// The copy to edit, once the host's files were read.
    fn mirror(&self) -> Option<Arc<Mirror>> {
        match &self.state {
            State::Ready(mirror) => Some(mirror.clone()),
            State::Loading | State::Failed(_) => None,
        }
    }

    fn label(&self) -> &str {
        &self.place.label
    }
}

/// Rows that act on this computer, or list what only it knows, on pages a
/// host also has.
const HERE_ONLY: &[&str] = &[
    "config-daemon-core",
    "config-daemon-remote",
    "general-auto-move-hosts",
    "general-auto-moves",
    "general-launch-at-login",
    "general-mcp-config",
];

impl Section {
    /// Whether the page only edits the settings files, so it can edit a
    /// host's. The others show sign-ins, services, and devices of the
    /// computer the app runs on.
    pub(super) const fn for_hosts(self) -> bool {
        matches!(
            self,
            Self::General
                | Self::Theme
                | Self::Fonts
                | Self::Sidebar
                | Self::Tabs
                | Self::StatusBar
                | Self::Indicators
                | Self::Chat
                | Self::Notifications
                | Self::Sound
                | Self::Labs
                | Self::Configuration
        )
    }
}

impl SettingsWindow {
    pub(super) fn place(&self) -> Place {
        self.host
            .as_ref()
            .map_or(Place::Here, |host| Place::Host(host.place.clone()))
    }

    pub(super) fn mirror(&self) -> Option<Arc<Mirror>> {
        self.host.as_ref()?.mirror()
    }

    pub(super) fn offers(&self, section: Section) -> bool {
        self.host.is_none() || section.for_hosts()
    }

    pub(super) fn offers_row(&self, id: &str) -> bool {
        self.host.is_none() || !HERE_ONLY.contains(&id)
    }

    /// Whether Herdr's file can be written for the place shown. This
    /// computer's is read-only on Windows; a host's is changed on the host.
    pub(super) fn herdr_writable(&self) -> bool {
        cfg!(unix) || self.host.is_some()
    }

    pub(super) fn can_edit(&self, scope: Scope) -> bool {
        scope == Scope::App || self.herdr_writable()
    }

    /// The panes the section list shows.
    pub(super) fn panes(&self) -> impl Iterator<Item = Pane> + '_ {
        Pane::ALL
            .iter()
            .copied()
            .filter(|pane| self.offers(pane.root()))
    }

    /// The font the window itself is drawn in.
    pub(super) fn ui_font(&self) -> &FontConfig {
        self.host.as_ref().map_or(&self.config.ui, |host| &host.ui)
    }

    /// Whether a change is still on its way to the host.
    pub(super) fn sending(&self) -> bool {
        self.host.as_ref().is_some_and(|host| host.pushing)
    }

    /// Whether closing has something to wait for. A host's files being read
    /// again is not: nothing of the person's is lost with that.
    pub(super) fn settling(&self) -> bool {
        if self.host.is_some() {
            self.saving || self.quitting || self.sending()
        } else {
            self.busy()
        }
    }

    /// Makes this new model one for `place`. Until its files are read, pages
    /// that need a config hold the defaults, which nothing can save.
    pub(super) fn show_host(&mut self, place: HostPlace, cx: &mut Context<Self>) {
        let config = std::mem::take(&mut self.config);
        self.loaded_config = Default::default();
        self.shared = None;
        self.error = None;
        self.host = Some(HostSettings::new(place, config.ui, cx));
    }

    /// Reads the host's files for the first time, or again after that failed.
    pub(super) fn open_host(&mut self, cx: &mut Context<Self>) {
        let Some(host) = &mut self.host else {
            return;
        };
        if let State::Failed(_) = host.state
            && let RemoteHost::Ssh(target) = &host.place.host
        {
            // The person asked again, so do not wait out the last failure.
            sheprd_client::forget_ssh_failures(target);
        }
        host.state = State::Loading;
        let (io, cancel) = (host.io.clone(), host.cancel.clone());
        let theme = self.theme.clone();
        let work = cx.background_executor().spawn(async move {
            let mirror = Mirror::open(io, cancel).map_err(|error| explain(&error))?;
            let loaded = mirror
                .load(theme)
                .map_err(|error| mirror.on_host(error.localize()))?;
            Ok((mirror, loaded))
        });
        cx.spawn(async move |this, cx| {
            let result: Result<(Mirror, Loaded), String> = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(host) = &mut this.host else {
                    return;
                };
                match result {
                    Ok((mirror, loaded)) => {
                        host.state = State::Ready(Arc::new(mirror));
                        this.apply_host_loaded(Ok(loaded), cx);
                        this.select_edited_theme(cx);
                    }
                    Err(error) => host.state = State::Failed(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Reads the host's files again, for the Reload buttons.
    pub(super) fn reload_host(&mut self, cx: &mut Context<Self>) {
        let Some(mirror) = self.host.as_ref().and_then(HostSettings::mirror) else {
            return self.open_host(cx);
        };
        // A reread would drop a change that has not reached the host.
        if self.busy() || self.sending() {
            return;
        }
        let theme = self.theme.clone();
        self.reload_with(
            move || {
                mirror.refresh()?;
                mirror.load(theme)
            },
            cx,
        );
    }

    /// Shows what was loaded for the host. Unlike this computer's settings it
    /// changes nothing else: not the theme, language, sounds, or shortcuts of
    /// the running app.
    pub(super) fn apply_host_loaded(
        &mut self,
        loaded: crate::Result<Loaded>,
        cx: &mut Context<Self>,
    ) {
        self.load_revision = self.load_revision.wrapping_add(1);
        self.drop_number_preview(cx);
        match loaded {
            Ok(loaded) => {
                self.loaded_config = loaded.config.clone();
                self.config = loaded.config;
                self.rebase_sidebar_draft();
                self.shared = loaded.shared;
                self.error = loaded.error;
            }
            Err(error) => {
                let error = explain(&error);
                let error = match self.mirror() {
                    Some(mirror) => mirror.on_host(error),
                    None => error,
                };
                self.error = Some(fl!("settings-error-reload", error = error));
            }
        }
        self.sync_appearance(cx);
        cx.notify();
    }

    /// The window looks like the rest of this app, whatever the host's own
    /// settings say.
    pub(super) fn follow_app_appearance(&mut self, cx: &mut Context<Self>) {
        let Some(appearance) = cx.try_global::<crate::app::InitialAppearance>() else {
            return;
        };
        let (font, theme) = (appearance.config.ui.clone(), appearance.theme.clone());
        if let Some(host) = &mut self.host {
            host.ui = font;
        }
        self.theme = theme;
        self.sync_appearance(cx);
    }

    /// The host's theme for the page previews, when its colours are at hand.
    pub(super) fn host_theme(&self) -> Option<Theme> {
        self.host.as_ref()?;
        self.prepared_app_theme(&self.config.theme, self.themes.editing_light)
            .map(|theme| theme.styled_for(&self.config))
    }

    /// Saves a theme for the host. This app's own look stays, so there is no
    /// draft to try out first.
    pub(super) fn save_host_theme(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let shared = choice.scope == Scope::Herdr;
        if !shared {
            self.config.theme = choice.name.clone();
        }
        let operation = self.theme_operation(&ThemeIntent::settled(choice, self.shared.clone()));
        self.save_with(move || operation(None), self.loader(cx), shared, cx);
    }

    /// Where a host's settings files are, for their rows.
    pub(super) fn host_file_note(&self) -> Option<String> {
        let host = self.host.as_ref()?;
        Some(fl!("settings-host-file", host = host.label()))
    }

    /// Sends what the last saves changed. One push runs at a time; a save
    /// during it is sent by the next.
    pub(super) fn push_to_host(&mut self, cx: &mut Context<Self>) {
        let Some(host) = &mut self.host else {
            return;
        };
        if host.failure.is_some() {
            return self.recover_host(cx);
        }
        let Some(mirror) = host.mirror() else {
            return;
        };
        if host.pushing {
            host.push_again = true;
            return;
        }
        host.pushing = true;
        host.push_again = false;
        let retained = cx.entity();
        let work = cx.background_executor().spawn(async move { mirror.push() });
        cx.spawn(async move |_, cx| {
            let result = work.await;
            retained.update(cx, |this, cx| this.pushed(result, cx));
        })
        .detach();
        cx.notify();
    }

    fn pushed(&mut self, result: crate::Result<mirror::Sent>, cx: &mut Context<Self>) {
        let Some(host) = &mut self.host else {
            return;
        };
        host.pushing = false;
        let again = std::mem::take(&mut host.push_again);
        let place = host.place.clone();
        match result {
            Ok(sent) => {
                if sent.herdr {
                    self.reload_daemons(&place.host, cx);
                }
                if again {
                    return self.push_to_host(cx);
                }
            }
            Err(error) => {
                // The person sees why before the window goes.
                self.closing = None;
                self.next = None;
                self.flushing = false;
                let failure = match error {
                    // The host's version is shown now, so there is nothing
                    // left to reload.
                    crate::Error::ConfigFile { source, .. }
                        if matches!(
                            source.downcast_ref(),
                            Some(crate::herdr_settings::Error::RemoteConflict)
                        ) =>
                    {
                        fl!("settings-host-conflict", host = place.label)
                    }
                    error => fl!(
                        "settings-host-save-failed",
                        host = place.label,
                        error = explain(&error)
                    ),
                };
                self.error = Some(failure.clone());
                if let Some(host) = &mut self.host {
                    host.failure = Some(failure);
                }
                self.recover_host(cx);
            }
        }
        self.finish_close(cx);
        cx.notify();
    }

    /// Whether a push failed and the copy still holds what was not sent.
    pub(super) fn push_failed(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.failure.is_some())
    }

    /// Puts the copy and the pages back to what the host has after a failed
    /// push. Never beside a save, which could write its own version over that:
    /// one still running calls this again when it is done.
    fn recover_host(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(mirror) = self.mirror() else {
            return;
        };
        self.loading = true;
        let theme = self.theme.clone();
        let retained = cx.entity();
        let work = cx.background_executor().spawn(async move {
            mirror.recover()?;
            mirror.load(theme)
        });
        cx.spawn(async move |_, cx| {
            let loaded = work.await;
            retained.update(cx, |this, cx| {
                this.loading = false;
                if this.quitting {
                    return;
                }
                let failure = this.host.as_mut().and_then(|host| host.failure.take());
                this.apply_host_loaded(loaded, cx);
                this.error = failure.or(this.error.take());
                this.finish_close(cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Asks every session on `host` to read Herdr's settings again. Only the
    /// shown one does so now; the others do when next shown.
    fn reload_daemons(&mut self, host: &RemoteHost, cx: &mut Context<Self>) {
        let failure = self.source.update(cx, |source, _| {
            let mut failure = None;
            for endpoint in &mut source.endpoints {
                if endpoint.connection.target.remote_host().as_ref() == Some(host)
                    && let Err(error) = endpoint.reload_config()
                {
                    failure.get_or_insert(error);
                }
            }
            failure
        });
        if let Ok(Some(error)) = failure {
            self.status = Some(fl!(
                "settings-saved-daemon-unqueued",
                error = error.localize()
            ));
        }
    }

    /// Every place the picker offers: this computer, each host that is not
    /// paused, and the one shown.
    pub(super) fn places(&self, cx: &App) -> Vec<Place> {
        let mut places = vec![Place::Here];
        if let Some(source) = self.source.upgrade() {
            places.extend(host_places(source.read(cx)));
        }
        let shown = self.place();
        if !places.iter().any(|place| place.same(&shown)) {
            places.push(shown);
        }
        places
    }

    /// Redraws the picker when the main window's hosts changed.
    pub(super) fn sync_places(&mut self, cx: &mut Context<Self>) {
        let places = self.places(cx);
        if self.places_seen != places {
            self.places_seen = places;
            cx.notify();
        }
    }

    /// Opens the picker, keeping the places it lists: hosts can come and go
    /// before one is picked.
    pub(super) fn open_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let places = self.places(cx);
        let shown = self.place();
        let selected = places
            .iter()
            .position(|place| place.same(&shown))
            .unwrap_or(0);
        let options = places.iter().map(place_name).collect();
        self.places_listed = places;
        self.open_dropdown(DropdownField::Place, options, selected, window, cx);
    }

    /// Goes to the place the open picker lists at `index`.
    pub(super) fn pick_place(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.dropdown = None;
        window.focus(&self.focus, cx);
        let listed = std::mem::take(&mut self.places_listed);
        if let Some(place) = listed.into_iter().nth(index) {
            self.request_place(place, self.section, window, cx);
        }
        cx.notify();
    }

    /// Shows `section` of `place` in this window, once what this one still
    /// has to save is saved.
    pub(super) fn request_place(
        &mut self,
        place: Place,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quitting {
            return;
        }
        if self.place().same(&place) {
            // Back to the place shown before the switch away was done.
            if self.next.take().is_some() {
                self.closing = None;
                self.status = None;
            }
            return;
        }
        if self.closing.is_some() {
            self.next = Some((place, section));
        } else if self.should_close(window, cx) {
            let (source, handle) = (self.source.clone(), window.window_handle());
            self.next = Some((place.clone(), section));
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    super::open::show(source, place, section, window, cx)
                });
            });
        } else if self.closing.is_some() {
            self.next = Some((place, section));
        }
    }

    /// The picker above the section list, once there is a host to pick.
    pub(super) fn place_picker(&self, cx: &mut Context<Self>) -> Option<Div> {
        const FIELD: DropdownField = DropdownField::Place;
        let places = self.places(cx);
        if places.len() < 2 {
            return None;
        }
        let shown = self.place();
        let current = places
            .iter()
            .find(|place| place.same(&shown))
            .map(place_name)
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let (opener, picker, dismisser) = (view.clone(), view.clone(), view);
        Some(
            div()
                .debug_selector(|| "settings-place".into())
                .flex()
                .flex_col()
                .gap(px(4.))
                .pb(px(6.))
                .child(
                    div()
                        .px(px(2.))
                        .text_size(px(11.))
                        .text_color(rgb(self.theme.subtext()))
                        .child(fl!("settings-place-label")),
                )
                .child(
                    ui::dropdown(
                        &self.theme,
                        FIELD.selector(),
                        current,
                        false,
                        !self.quitting && self.closing.is_none(),
                        self.dropdown.as_ref().filter(|open| open.field == FIELD),
                        move |window, cx| {
                            let _ = opener.update(cx, |this, cx| this.open_places(window, cx));
                        },
                        move |index, window, cx| {
                            let _ =
                                picker.update(cx, |this, cx| this.pick_place(index, window, cx));
                        },
                        move |window, cx| {
                            let _ =
                                dismisser.update(cx, |this, cx| this.close_dropdown(window, cx));
                        },
                    )
                    .w_full()
                    .min_w_0()
                    .role(Role::Button)
                    .aria_label(fl!("settings-place-label")),
                ),
        )
    }

    /// Under a host's section list: where the missing pages are.
    pub(super) fn place_note(&self) -> Option<Div> {
        self.host.as_ref()?;
        Some(
            div()
                .debug_selector(|| "settings-place-note".into())
                .flex_none()
                .px(px(2.))
                .text_size(px(11.))
                .line_height(px(15.))
                .text_color(rgb(self.theme.subtext()))
                .child(fl!("settings-place-note")),
        )
    }

    /// What the body shows until the host's files were read.
    pub(super) fn host_waiting(&self, cx: &mut Context<Self>) -> Option<Div> {
        let host = self.host.as_ref()?;
        let theme = &self.theme;
        let row = match &host.state {
            State::Ready(_) => return None,
            State::Loading => ui::row(
                theme,
                "settings-host-loading",
                fl!("settings-host-loading", host = host.label()),
            ),
            State::Failed(error) => ui::row(
                theme,
                "settings-host-failed",
                fl!("settings-host-failed", host = host.label()),
            )
            .description(error.clone())
            .control(
                ui::button(
                    theme,
                    "settings-host-retry",
                    fl!("settings-host-retry"),
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_host(cx))),
            ),
        };
        Some(ui::card(theme).child(row.last()))
    }

    /// The footer while nothing went wrong.
    pub(super) fn host_footer(&self) -> Option<String> {
        let host = self.host.as_ref()?;
        Some(match &host.state {
            State::Ready(_) if host.pushing => fl!("settings-host-saving", host = host.label()),
            State::Ready(_) => fl!("settings-host-saved", host = host.label()),
            State::Loading => fl!("settings-host-loading", host = host.label()),
            State::Failed(_) => fl!("settings-host-failed", host = host.label()),
        })
    }
}

/// Why a host's files could not be read or written, with the cause, such as
/// SSH's: which of them it was is what the person can fix.
fn explain(error: &crate::Error) -> String {
    match error {
        crate::Error::ConfigFile { uri: None, source } => {
            super::remote_history::describe(source.as_ref())
        }
        error => error.localize(),
    }
}

pub(super) fn place_name(place: &Place) -> SharedString {
    match place {
        Place::Here => fl!("settings-place-here").into(),
        Place::Host(host) => host.label.clone().into(),
    }
}

/// The window's title for `place`.
pub(super) fn title(place: &Place) -> String {
    match place {
        Place::Here => fl!("settings-title"),
        Place::Host(host) => fl!("settings-host-title", host = host.label.as_str()),
    }
}

/// The hosts whose files a script can reach, one for each host however many
/// of its sessions are listed. A paused one is left alone.
fn host_places(source: &SheprdWindow) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for endpoint in &source.endpoints {
        let Some(place) = endpoint_place(endpoint) else {
            continue;
        };
        if !source.device_paused(&endpoint.id) && !places.iter().any(|known| known.same(&place)) {
            places.push(place);
        }
    }
    places
}

/// The place to edit `endpoint`'s settings at, or `None` for this computer
/// and for devices scripts do not reach, such as a cloud provider's.
pub(crate) fn endpoint_place(endpoint: &crate::endpoint::Endpoint) -> Option<Place> {
    let host = endpoint.connection.target.remote_host()?;
    Some(Place::Host(HostPlace {
        host,
        label: endpoint.label.clone(),
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
