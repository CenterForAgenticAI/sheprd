//! Settings and app services: config, themes, fonts, shortcuts, keeping the
//! machine awake, sounds, updates, and integrations. Reading and changing
//! the settings files, listing themes and sounds, the agent skill, logs, and
//! diagnostics need no running app, so the command line does those itself.
use super::app::Switch;
use serde::{Deserialize, Serialize};

/// Listing installed fonts or integrations, or asking for the latest
/// release, can take a few seconds.
const LIST_WAIT_SECONDS: u64 = 15;
/// Saving a theme or a font waits for the file lock other saves may hold.
const SAVE_WAIT_SECONDS: u64 = 10;
/// The longest `caffeine on --for`: a day.
pub const MAX_CAFFEINE_SECONDS: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SettingsOp {
    /// Reread Herdr's config and this app's, as the shortcut does.
    ReloadConfig,
    /// Configured fonts the app's text system does not have.
    CheckConfig,
    /// Choose and save a color theme.
    Theme {
        name: String,
    },
    /// The font families the app can use.
    Fonts,
    /// Choose and save the font of every face; none goes back to the default.
    Font {
        #[serde(default)]
        name: Option<String>,
    },
    /// The window's shortcuts, and whether each of Herdr's custom commands
    /// can be reached from this client.
    Keybinds,
    /// Report, or change for `seconds` (none: until changed again).
    Caffeine {
        #[serde(default)]
        switch: Option<Switch>,
        #[serde(default)]
        seconds: Option<u64>,
    },
    Sound {
        sound: Sound,
    },
    Bell,
    /// Ask for the latest release; never downloads or installs.
    CheckUpdate,
    Update,
    /// Status of the local coding agent CLI auto-updater.
    CliUpdates,
    /// Trigger an immediate update of installed local coding agent CLIs (or
    /// one named agent).
    RunCliUpdates {
        #[serde(default)]
        agent: Option<String>,
    },
    /// Install the release the updater offers, through download, install,
    /// and restart. Unconfirmed, it only shows the app's update dialog.
    /// `confirmed` says the user approved it in another Sheprd that reaches
    /// this machine (`sheprd host update` there); a caller in a Herdr pane
    /// or terminal of this app cannot confirm it.
    /// `password`, from that Sheprd's user, authorizes a Linux package
    /// install in place of the system authentication prompt no one may be
    /// at; `remember` asks this computer not to ask again for Sheprd updates.
    InstallUpdate {
        #[serde(default)]
        confirmed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<UpdatePassword>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remember: bool,
    },
    /// The integrations Herdr offers the selected host.
    Integrations,
    /// The locale the windows show, and what chose it. Changing the
    /// `language` setting is a file edit the command line makes itself.
    Language,
}

/// The account password that authorizes a Linux package update. Never
/// shown in logs, and wiped when dropped.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UpdatePassword(String);

impl UpdatePassword {
    pub fn new(password: String) -> Self {
        Self(password)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for UpdatePassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UpdatePassword(..)")
    }
}

impl Drop for UpdatePassword {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

impl SettingsOp {
    pub fn wait_seconds(&self) -> u64 {
        match self {
            Self::Fonts | Self::Integrations | Self::CheckUpdate => LIST_WAIT_SECONDS,
            Self::Theme { .. } | Self::Font { .. } => SAVE_WAIT_SECONDS,
            _ => 0,
        }
    }
}

/// The notification sounds Herdr names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    Done,
    Request,
}

/// The control socket names sounds in its own JSON form; Herdr's type keeps
/// the vendored wire form.
impl From<Sound> for sheprd_client::protocol::SemanticNotificationSound {
    fn from(sound: Sound) -> Self {
        match sound {
            Sound::Done => Self::Done,
            Sound::Request => Self::Request,
        }
    }
}

impl Sound {
    pub const ALL: [Self; 2] = [Self::Done, Self::Request];

    pub fn name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Request => "request",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingInfo {
    pub name: String,
    pub label: String,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomInfo {
    pub label: String,
    pub keys: String,
    /// "runs", "shadowed", "taken", "needs_modifier", "no_prefix",
    /// "over_limit", or "unsupported".
    pub reach: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationInfo {
    pub id: String,
    pub label: String,
    /// "not_installed", "current", "outdated", or "unavailable".
    pub status: String,
}

/// Bytes reported by the updater during a download. Zero total means unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub received: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    /// What only the running app can check about the settings: configured
    /// fonts its text system does not have.
    Config {
        missing_fonts: Vec<String>,
    },
    Fonts {
        fonts: Vec<String>,
    },
    Keybinds {
        bindings: Vec<BindingInfo>,
        custom: Vec<CustomInfo>,
    },
    /// "off", "pending", or "on".
    Caffeine {
        state: String,
        /// Seconds until a timed hold ends, when one was set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seconds: Option<u64>,
    },
    /// `state` is "disabled", "idle", "checking", "current", "available",
    /// "downloading", "ready", "installing", "homebrew", "upgrading",
    /// "restart", "restarting", "cancelling", or "error".
    Update {
        state: String,
        latest: Option<String>,
        /// The running app's version; absent from apps that predate it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<String>,
        /// Keep the counters out of every Response when no download is active.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        download: Option<Box<Download>>,
        /// Why updates are disabled, or what failed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Integrations {
        integrations: Vec<IntegrationInfo>,
    },
    CliUpdates {
        auto_update: bool,
        running: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_check_secs_ago: Option<u64>,
        agents: Vec<CliUpdateAgentInfo>,
    },
    Language(LanguageInfo),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliUpdateAgentInfo {
    /// Stable agent identifier (e.g. `"codex"`).
    pub agent: String,
    /// Human-readable agent name (e.g. `"Codex"`).
    pub name: String,
    /// `"idle"`, `"updating"`, `"updated"`, `"up_to_date"`, `"skipped"`, or `"failed"`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageInfo {
    /// The `language` setting: "system" or a BCP 47 tag.
    pub configured: String,
    /// The pseudo-locale QA shows over the setting, when one is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pseudo: Option<String>,
    /// The BCP 47 tag of the locale the windows show.
    pub locale: String,
    /// "ltr" or "rtl".
    pub direction: String,
}

#[cfg(test)]
mod tests;
