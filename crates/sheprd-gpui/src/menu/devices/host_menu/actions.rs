//! The rows each kind of device's menu offers.
use super::tags::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Rename,
    /// Shows and picks which transport route connects to this SSH device.
    Route,
    /// Shows whether the device's own Sheprd app runs, and starts it.
    App,
    /// Toggles the device's mute, which silences everything on it.
    Mute,
    /// Toggles whether the device is paused: listed, but not connected.
    Pause,
    /// Pauses every saved remote device (leaving Local running), or resumes
    /// them all when every one of them is already paused.
    PauseOthers,
    /// Toggles `[devices.<id>] keybindings` between local and server.
    ServerKeybindings,
    /// Forwards one of the host's listening ports to this computer.
    #[cfg(unix)]
    ForwardPort,
    /// Picks `[devices.<id>] theme`, the terminal's colors on this device.
    Theme,
    /// Opens Settings for the host, or for this computer from Local's menu.
    Settings,
    /// Picks the section the device lists under, or the tags it also carries.
    Tags(Mode),
    /// Opens Settings > Cloud devices on the device's provider.
    #[cfg(feature = "cloud")]
    ProviderSettings,
    /// Installs the pinned herdr-core on the device unless it has one.
    InstallCore,
    /// Runs the configured setup script on the cloud device again.
    #[cfg(feature = "cloud")]
    RunSetup,
    Remove,
}

impl Action {
    /// Whether this row renders a right-aligned on/off switch and belongs in
    /// the sheet's switch section.
    pub(super) fn is_toggle(self) -> bool {
        matches!(
            self,
            Self::Mute | Self::PauseOthers | Self::ServerKeybindings
        )
    }
}

/// Each row's action and the message naming it. Pause lives in the sheet
/// header's power switch rather than as a list row.
pub(super) const SSH_ACTIONS: &[(Action, &str)] = &[
    (Action::Rename, "host-menu-rename"),
    (Action::Route, "host-menu-route"),
    (Action::App, "host-menu-app"),
    (Action::Tags(Mode::MoveTo), "device-tags-move-to"),
    (Action::Tags(Mode::AlsoTagged), "device-tags-also-tagged"),
    (Action::Mute, "host-menu-mute"),
    (Action::ServerKeybindings, "host-menu-server-keybindings"),
    // Port forwards need an `ssh` control master, which Windows OpenSSH lacks.
    #[cfg(unix)]
    (Action::ForwardPort, "host-menu-forward-port"),
    (Action::Theme, "host-menu-theme"),
    (Action::Settings, "host-menu-settings"),
    (Action::InstallCore, "host-menu-install-core"),
    (Action::Remove, "host-menu-remove"),
];

/// A WSL distribution has no SSH profile for the other rows to change.
pub(super) const WSL_ACTIONS: &[(Action, &str)] = &[
    (Action::Settings, "host-menu-settings"),
    (Action::Mute, "host-menu-mute"),
    (Action::Remove, "host-menu-remove"),
];

/// Port forwards, server keybindings, and the terminal theme go through the
/// SSH profile, which a cloud device does not have.
#[cfg(feature = "cloud")]
pub(super) const CLOUD_ACTIONS: &[(Action, &str)] = &[
    (Action::Rename, "host-menu-rename"),
    (Action::Tags(Mode::MoveTo), "device-tags-move-to"),
    (Action::Tags(Mode::AlsoTagged), "device-tags-also-tagged"),
    (Action::Mute, "host-menu-mute"),
    (Action::ProviderSettings, "host-menu-cloud-settings"),
    (Action::RunSetup, "host-menu-run-setup"),
    (Action::InstallCore, "host-menu-install-core"),
    (Action::Remove, "host-menu-remove"),
];

/// This computer is not saved anywhere, so it offers only its groups,
/// settings, and mute when no saved remote devices exist.
pub(super) const LOCAL_ACTIONS: &[(Action, &str)] = &[
    (Action::Tags(Mode::MoveTo), "device-tags-move-to"),
    (Action::Tags(Mode::AlsoTagged), "device-tags-also-tagged"),
    (Action::Settings, "host-menu-settings"),
    (Action::Mute, "host-menu-mute"),
];

/// When saved remote devices exist, Local's menu also offers pausing them all
/// at once (or resuming them all when already paused).
pub(super) const LOCAL_ACTIONS_WITH_REMOTES: &[(Action, &str)] = &[
    (Action::Tags(Mode::MoveTo), "device-tags-move-to"),
    (Action::Tags(Mode::AlsoTagged), "device-tags-also-tagged"),
    (Action::Settings, "host-menu-settings"),
    (Action::Mute, "host-menu-mute"),
    (Action::PauseOthers, "host-menu-pause-others"),
];
