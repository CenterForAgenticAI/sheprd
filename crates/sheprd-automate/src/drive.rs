//! Which terminals a host's automations drive: Herdr 1 through its command
//! line, herdr-core through its socket, or Sheprd's tmux server. `terminals`
//! in `config.toml` chooses; without it, the terminal backend the Sheprd
//! desktop on this host is set to, so scheduled agents land where the user's
//! own do; without that either, Herdr 1 when it is installed, as Sheprd
//! leaves a user's Herdr 1 sessions where they are, else herdr-core.

use crate::{herdr::Herdr, herdr_core::HerdrCore, settings::Settings, tmux::TmuxDrive};
use sheprd_automation::report::Terminals;
use sheprd_backend::TerminalBackend;
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

#[derive(Clone, Debug)]
pub enum Drive {
    Herdr(Herdr),
    HerdrCore(HerdrCore),
    Tmux(TmuxDrive),
}

impl Drive {
    pub fn new(settings: &Settings) -> Self {
        Self::choose(
            settings,
            desktop_backend(),
            crate::herdr::find().is_absolute(),
        )
    }

    fn choose(
        settings: &Settings,
        desktop: Option<TerminalBackend>,
        herdr_installed: bool,
    ) -> Self {
        let herdr = || Herdr::new(settings.herdr.clone(), settings.herdr_session.clone());
        let core = || HerdrCore::new(settings.herdr_core.clone());
        let chosen = settings.terminals.or(desktop.map(|backend| match backend {
            TerminalBackend::Herdr => Terminals::Herdr,
            TerminalBackend::Core => Terminals::HerdrCore,
            TerminalBackend::Tmux => Terminals::Tmux,
        }));
        match chosen {
            Some(Terminals::Herdr) => Self::Herdr(herdr()),
            Some(Terminals::HerdrCore) => Self::HerdrCore(core()),
            Some(Terminals::Tmux) => Self::Tmux(TmuxDrive::new()),
            None if settings.herdr.is_some() || herdr_installed => Self::Herdr(herdr()),
            None => Self::HerdrCore(core()),
        }
    }

    pub fn terminals(&self) -> Terminals {
        match self {
            Self::Herdr(_) => Terminals::Herdr,
            Self::HerdrCore(_) => Terminals::HerdrCore,
            Self::Tmux(_) => Terminals::Tmux,
        }
    }

    /// This drive for one step: each Herdr 1 call ends when `stop` is set or
    /// `deadline` passes. herdr-core's and tmux's steps take the same limits
    /// as an `Until` with every call that can wait (see `steps::execute`).
    pub fn bounded(&self, stop: Arc<AtomicBool>, deadline: Instant) -> Self {
        match self {
            Self::Herdr(herdr) => Self::Herdr(herdr.bounded(stop, deadline)),
            Self::HerdrCore(core) => Self::HerdrCore(core.clone()),
            Self::Tmux(tmux) => Self::Tmux(tmux.clone()),
        }
    }
}

/// The terminal backend the Sheprd desktop on this host is set to, read
/// from its settings the way the app reads them: the overrides first, then
/// a personal `config-gpui.toml`, in Sheprd's folder, then Herdr's older
/// one. `None` when no desktop setting names one, or none can be read.
fn desktop_backend() -> Option<TerminalBackend> {
    let root = sheprd_client::local_path::config_root().ok()?;
    [
        sheprd_client::local_path::CONFIG_DIR_NAME,
        sheprd_client::local_path::LEGACY_CONFIG_DIR_NAME,
    ]
    .into_iter()
    .find_map(|dir| settings_backend(&root.join(dir).join("config-gpui.toml")))
}

/// The backend the settings at `path`, or their overrides, choose.
fn settings_backend(path: &Path) -> Option<TerminalBackend> {
    let read = |path: &Path| sheprd_client::settings_files::read(path).ok().flatten();
    let overrides = read(&sheprd_client::settings_files::overrides_path(path));
    let personal = read(path);
    let text = overrides.or_else(|| {
        personal
            .as_deref()
            .and_then(sheprd_client::settings_files::personal)
            .map(str::to_owned)
    })?;
    backend_in(&text)
}

/// What `terminal_backend`, or the older `herdr_2_terminals`, says in a
/// settings file, as the app resolves the two. A tmux choice holds even
/// where this build of the app could not run it: the daemon can.
fn backend_in(text: &str) -> Option<TerminalBackend> {
    #[derive(serde::Deserialize)]
    struct Choice {
        terminal_backend: Option<TerminalBackend>,
        herdr_2_terminals: Option<bool>,
    }
    let choice = toml::from_str::<Choice>(text).ok()?;
    choice.terminal_backend.or(choice
        .herdr_2_terminals
        .map(|core| TerminalBackend::selected(None, core, true)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
