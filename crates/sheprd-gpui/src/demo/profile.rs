//! A demo's profile: the folder that is its home, settings, and state, the
//! environment the demo app runs in, and starting, finding, and stopping
//! the app that runs in one.

use super::{Error, FLAG};
use sheprd_control_protocol::{
    protocol::{Call, Caller, Request, Response, app::AppOp},
    socket,
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Set only in the demo app: its profile folder.
pub(super) const VARIABLE: &str = "SHEPRD_DEMO_PROFILE";
/// Variables the demo app keeps from the launcher's environment: the
/// language and log level, and what a Linux desktop needs to show a window
/// and notifications. No token, socket, or path of the person's.
pub(super) const KEPT: [&str; 9] = [
    "LANG",
    "LC_ALL",
    "RUST_LOG",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "DBUS_SESSION_BUS_ADDRESS",
];
/// A profile no app answers for is removed once it is this old, so one
/// whose app is still starting is left alone.
const STALE: Duration = Duration::from_secs(120);

/// One demo's folder and everything in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    root: PathBuf,
}

impl Profile {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn journal(&self) -> PathBuf {
        self.root.join("journal.jsonl")
    }

    pub(super) fn projects(&self) -> PathBuf {
        self.root.join("projects")
    }

    fn config_home(&self) -> PathBuf {
        self.root.join("config")
    }

    pub(super) fn core_socket(&self) -> PathBuf {
        self.root.join("core.sock")
    }

    /// The demo app's state folder, as `local_path::state_dir` finds it
    /// from the `XDG_STATE_HOME` [`Self::environment`] sets.
    fn state_dir(&self) -> PathBuf {
        self.root.join("state").join("herdr").join("gpui")
    }

    /// The demo app's whole environment, besides [`KEPT`].
    pub(super) fn environment(&self) -> Vec<(&'static str, OsString)> {
        let path = |name: &str| self.root.join(name).into_os_string();
        let absent = path("herdr-absent.sock");
        vec![
            (VARIABLE, self.root.clone().into_os_string()),
            ("HOME", path("home")),
            ("XDG_CONFIG_HOME", self.config_home().into_os_string()),
            ("XDG_STATE_HOME", path("state")),
            ("XDG_DATA_HOME", path("data")),
            ("XDG_CACHE_HOME", path("cache")),
            ("TMPDIR", path("tmp")),
            ("HC_SOCKET", self.core_socket().into_os_string()),
            ("HC_SESSION", "demo".into()),
            ("HERDR_SOCKET_PATH", absent.clone()),
            ("HERDR_CLIENT_SOCKET_PATH", absent),
            (
                "HERDR_CONFIG_PATH",
                self.config_home()
                    .join("herdr")
                    .join("config.toml")
                    .into_os_string(),
            ),
            ("PATH", "/usr/bin:/bin".into()),
            ("SHELL", "/bin/sh".into()),
        ]
    }

    /// Makes the folders and the settings a demo opens with: herdr-core for
    /// every terminal.
    pub(super) fn create(&self) -> Result<(), Error> {
        for name in ["home", "state", "data", "cache", "tmp", "projects"] {
            std::fs::create_dir_all(self.root.join(name))?;
        }
        let config = self
            .config_home()
            .join(sheprd_client::local_path::CONFIG_DIR_NAME);
        std::fs::create_dir_all(&config)?;
        std::fs::write(
            config.join("config-gpui.toml"),
            "terminal_backend = \"herdr-core\"\n",
        )?;
        Ok(())
    }

    /// Whether a demo app answers in this profile. Blocking: a local
    /// connect, answered or refused at once.
    pub(crate) fn running(&self) -> bool {
        socket::address(&self.state_dir())
            .is_ok_and(|path| sheprd_client::Stream::connect(&path).is_ok())
    }

    /// Asks the demo app in this profile to quit, as `sheprd app quit`
    /// would ask it from inside. Blocking.
    pub(crate) fn quit(&self) -> Result<(), Error> {
        let path = socket::address(&self.state_dir()).map_err(Error::Quit)?;
        let request = Request::App(Call {
            caller: Caller::default(),
            op: AppOp::Quit,
        });
        match socket::call(&path, &request).map_err(Error::Quit)? {
            Response::Done { .. } => Ok(()),
            _ => Err(Error::NotRunning),
        }
    }

    /// The demo app's process ID, as it wrote it on starting.
    pub(crate) fn pid(&self) -> Option<u32> {
        std::fs::read_to_string(self.root.join("pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    /// How many entries the journal holds so far.
    pub(crate) fn journal_entries(&self) -> usize {
        std::fs::read(self.journal()).map_or(0, |bytes| {
            bytes.iter().filter(|byte| **byte == b'\n').count()
        })
    }
}

/// Every profile under `home`, newest first.
pub(crate) fn profiles(home: &Path) -> Vec<Profile> {
    let Ok(entries) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, Profile)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| {
            let made = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (made, Profile::new(entry.path()))
        })
        .filter(|(_, profile)| profile.projects().is_dir())
        .collect();
    found.sort_by_key(|(made, _)| std::cmp::Reverse(*made));
    found.into_iter().map(|(_, profile)| profile).collect()
}

/// Removes the profiles under `home` no app answers for and that are older
/// than [`STALE`]. Only folders that look like profiles are touched.
fn clean(home: &Path) {
    let now = SystemTime::now();
    for profile in profiles(home) {
        let old = std::fs::metadata(profile.root())
            .and_then(|meta| meta.modified())
            .is_ok_and(|made| now.duration_since(made).is_ok_and(|age| age > STALE));
        if old
            && !profile.running()
            && let Err(error) = std::fs::remove_dir_all(profile.root())
        {
            tracing::warn!(%error, profile = %profile.root().display(), "Could not remove an old demo profile");
        }
    }
}

/// Makes a new profile under `home` and starts the demo app in it, after
/// clearing away old profiles no demo runs in. Blocking: run it off the UI
/// thread.
#[cfg(unix)]
pub(crate) fn launch(home: &Path) -> Result<Profile, Error> {
    clean(home);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let profile = Profile::new(home.join(format!("{stamp}-{}", std::process::id())));
    profile.create()?;
    let mut command = sheprd_client::new_command(std::env::current_exe()?);
    command.arg(FLAG).env_clear();
    for name in KEPT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .envs(profile.environment())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = command.spawn()?;
    // Reaped when it quits, so a long-lived app that started it keeps no
    // zombie; a launcher that exits first leaves it to the system.
    std::thread::Builder::new()
        .name("demo-app".into())
        .spawn(move || drop(child.wait()))?;
    Ok(profile)
}

#[cfg(not(unix))]
pub(crate) fn launch(_home: &Path) -> Result<Profile, Error> {
    Err(Error::Unsupported)
}
