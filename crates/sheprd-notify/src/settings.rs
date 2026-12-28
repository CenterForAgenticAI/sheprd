//! Sheprd's own notification settings, the `[notifications]` table of its
//! config: where notices go, whether finished turns are told, the delay,
//! the quiet hours, and whether the daemon posts while no window runs. They
//! are Sheprd's alone, never Herdr's shared `[ui.toast]` settings, so the
//! app and the daemon read the same answer from the same file.

use chrono::Timelike;
use serde::Deserialize;
use sheprd_client::{protocol::ToastHerdrPosition, settings_files::MANAGED_HEADER};
use std::{
    fmt, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// The longest notification delay, in seconds.
pub const MAX_DELAY_SECONDS: u64 = 3600;
/// The delay when none is set.
pub const DEFAULT_DELAY_SECONDS: u64 = 1;
/// The config files read: the user's overrides, then the main file unless
/// it is a copy Sheprd manages.
const FILE: &str = "config-gpui.toml";
const LOCAL_FILE: &str = "config-gpui.local.toml";
/// The largest config file read.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{} is larger than {MAX_FILE_BYTES} bytes", path.display())]
    TooLarge { path: PathBuf },
    #[error("{}: {source}", path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
}

/// Where a notice that passes the policy is presented.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Off,
    /// In-app toasts, while a window runs.
    App,
    /// The OS notification center.
    #[default]
    System,
}

impl Delivery {
    /// As the config file writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::App => "app",
            Self::System => "system",
        }
    }
}

/// The `[notifications]` table. Each key overrides on its own; a missing
/// one keeps its default.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    delivery: Option<Delivery>,
    /// Before `delivery`, `true` asked for in-app toasts.
    enabled: Option<bool>,
    #[serde(deserialize_with = "optional_delay")]
    delay_seconds: Option<u64>,
    position: Option<ToastHerdrPosition>,
    finished: Option<bool>,
    quiet_hours: Option<QuietHours>,
    when_closed: Option<bool>,
    /// What Herdr's shared `[ui.toast]` asked for, which decided before
    /// Sheprd had a `delivery` of its own ([`legacy_delivery`]).
    #[serde(skip)]
    legacy: Option<Delivery>,
}

impl Settings {
    /// These settings with what Herdr's shared config asked for before
    /// `delivery` existed.
    pub fn with_legacy(mut self, legacy: Option<Delivery>) -> Self {
        self.legacy = legacy;
        self
    }

    /// Where notices go: `delivery` when set. A file from before it keeps
    /// what it chose then: `enabled = true` showed in-app toasts, and
    /// `enabled = false` turned them off unless Herdr's shared delivery was
    /// `system`; without either, Herdr's shared delivery decides. Only a
    /// setup that never chose gets the OS.
    pub fn delivery(&self) -> Delivery {
        match (self.delivery, self.enabled, self.legacy) {
            (Some(delivery), _, _) => delivery,
            (None, Some(true), _) => Delivery::App,
            (None, Some(false), Some(Delivery::System)) => Delivery::System,
            (None, Some(false), _) => Delivery::Off,
            (None, None, Some(legacy)) => legacy,
            (None, None, None) => Delivery::System,
        }
    }

    /// The delay set, if any.
    pub fn delay_seconds(&self) -> Option<u64> {
        self.delay_seconds
    }

    /// The delay before a change is told.
    pub fn delay(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.delay_seconds.unwrap_or(DEFAULT_DELAY_SECONDS))
    }

    /// The in-app toasts' corner, if one is set.
    pub fn position(&self) -> Option<ToastHerdrPosition> {
        self.position
    }

    /// The `finished` key, if set.
    pub fn finished_set(&self) -> Option<bool> {
        self.finished
    }

    /// Whether finished turns are told.
    pub fn finished(&self) -> bool {
        self.finished.unwrap_or(true)
    }

    pub fn quiet_hours(&self) -> Option<QuietHours> {
        self.quiet_hours
    }

    /// Whether the daemon posts while no Sheprd window runs, when notices
    /// go to the OS.
    pub fn when_closed(&self) -> bool {
        self.when_closed.unwrap_or(true)
    }

    /// Whether the daemon should run: notices go to the OS, and the user
    /// wants them while Sheprd is closed.
    pub fn background(&self) -> bool {
        self.delivery() == Delivery::System && self.when_closed()
    }

    /// Whether this moment falls in the quiet hours, by this machine's clock.
    pub fn quiet(&self) -> bool {
        self.quiet_hours.is_some_and(|hours| {
            let now = chrono::Local::now();
            hours.holds((now.hour() * 60 + now.minute()) as u16)
        })
    }

    /// Whether `news` should be told now, by delivery, quiet hours, and the
    /// finished setting. Mutes are the caller's to check.
    pub fn tells(&self, news: crate::News) -> bool {
        self.delivery() == Delivery::System
            && !self.quiet()
            && (news != crate::News::Finished || self.finished())
    }
}

/// What the daemon reads of Sheprd's config: the notification settings, the
/// language the user chose, and whether it keeps the app running.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub notifications: Settings,
    pub language: Option<sheprd_i18n::Language>,
    keep_running: Option<bool>,
}

impl Config {
    /// Whether the daemon starts the app again when it is not running: unless
    /// turned off, and never on Windows, where it cannot.
    pub fn keep_running(&self) -> bool {
        cfg!(not(windows)) && self.keep_running.unwrap_or(true)
    }

    /// Whether the daemon has anything to do, so its service should run.
    pub fn wants_service(&self) -> bool {
        self.keep_running() || self.notifications.background()
    }

    /// The config in `dir`, Sheprd's configuration directory: the user's
    /// overrides, or the config file when it is not a copy Sheprd manages.
    /// Missing files leave the defaults; other keys are not checked here,
    /// as the app reports them.
    pub fn load(dir: &Path, herdr_config: &Path) -> Result<Self, Error> {
        let legacy = read(herdr_config)
            .ok()
            .flatten()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .and_then(|table| legacy_delivery(&table));
        let mut config = Self::load_own(dir)?;
        config.notifications = config.notifications.with_legacy(legacy);
        Ok(config)
    }

    fn load_own(dir: &Path) -> Result<Self, Error> {
        for (name, managed_ok) in [(LOCAL_FILE, true), (FILE, false)] {
            let path = dir.join(name);
            let text = match read(&path)? {
                Some(text) => text,
                None => continue,
            };
            if !managed_ok && text.lines().next() == Some(MANAGED_HEADER) {
                continue;
            }
            return Self::parse(&text).map_err(|source| Error::Parse { path, source });
        }
        Ok(Self::default())
    }

    /// The files [`Self::load`] reads: in `dir`, and Herdr's own config.
    pub fn files(dir: &Path, herdr_config: &Path) -> [PathBuf; 3] {
        [
            dir.join(LOCAL_FILE),
            dir.join(FILE),
            herdr_config.to_owned(),
        ]
    }

    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        // Only these keys are read: the rest of the file is the app's.
        let value: toml::Table = toml::from_str(text)?;
        let mut picked = toml::Table::new();
        for key in ["notifications", "language", "keep_running"] {
            if let Some(value) = value.get(key) {
                picked.insert(key.to_owned(), value.clone());
            }
        }
        picked.try_into()
    }
}

fn read(path: &Path) -> Result<Option<String>, Error> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > MAX_FILE_BYTES => {
            return Err(Error::TooLarge {
                path: path.to_owned(),
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Error::Read {
                path: path.to_owned(),
                source,
            });
        }
    }
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Where Herdr's shared `[ui.toast]` in `herdr_config` sent notices, which
/// decided for Sheprd before it had a `delivery` of its own: `system` is the
/// OS, `herdr` (or the older `enabled = true`) in-app toasts, and `off` or
/// `terminal` nothing Sheprd shows. `None` when it says nothing.
pub fn legacy_delivery(herdr_config: &toml::Table) -> Option<Delivery> {
    let toast = herdr_config.get("ui")?.get("toast")?;
    match toast.get("delivery").and_then(toml::Value::as_str) {
        Some("system") => Some(Delivery::System),
        Some("herdr") => Some(Delivery::App),
        Some("off" | "terminal") => Some(Delivery::Off),
        _ => (toast.get("enabled").and_then(toml::Value::as_bool) == Some(true))
            .then_some(Delivery::App),
    }
}

fn optional_delay<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    delay(d).map(Some)
}

/// A delay in seconds, `0..=3600`.
pub fn delay<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let seconds = u64::deserialize(d)?;
    if seconds > MAX_DELAY_SECONDS {
        return Err(serde::de::Error::custom(
            "notifications.delay_seconds must be between 0 and 3600",
        ));
    }
    Ok(seconds)
}

/// A daily window when sounds, toasts, and OS notifications are held back,
/// written `22:00-08:00`. It may cross midnight; a window that ends where it
/// starts is empty. Times are this machine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuietHours {
    /// Minutes after midnight, the end excluded.
    start: u16,
    end: u16,
}

impl QuietHours {
    const MINUTES: u16 = 24 * 60;

    pub const fn at_hours(start: u16, end: u16) -> Self {
        Self {
            start: start * 60,
            end: end * 60,
        }
    }

    /// Reads `HH:MM-HH:MM`.
    pub fn parse(text: &str) -> Option<Self> {
        fn minutes(text: &str) -> Option<u16> {
            let (hours, minutes) = text.trim().split_once(':')?;
            let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
            (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
        }
        let (start, end) = text.split_once('-')?;
        Some(Self {
            start: minutes(start)?,
            end: minutes(end)?,
        })
    }

    /// Whether `minute`, counted from midnight, falls in the window.
    pub fn holds(self, minute: u16) -> bool {
        let minute = minute % Self::MINUTES;
        if self.start <= self.end {
            (self.start..self.end).contains(&minute)
        } else {
            minute >= self.start || minute < self.end
        }
    }
}

impl fmt::Display for QuietHours {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}:{:02}-{:02}:{:02}",
            self.start / 60,
            self.start % 60,
            self.end / 60,
            self.end % 60
        )
    }
}

impl<'de> Deserialize<'de> for QuietHours {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text)
            .ok_or_else(|| serde::de::Error::custom("quiet_hours must look like 22:00-08:00"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
