//! Demo mode (`docs/demo-mode-plan.md`). `sheprd --demo` starts a second
//! app in a profile of its own, under this user's state directory, and
//! exits. That app's environment names only the profile: its home, config,
//! state, and the herdr-core socket, where a made-up core
//! (`sheprd_demo::Server`) answers, and a Herdr 1 socket that does not exist.
//! It reads no login shell, never touches the keyring, and starts no daemon,
//! so the person's own sessions, sign-ins, and settings are out of its reach;
//! what its requests would have done goes to the profile's `journal.jsonl`.
#![forbid(unsafe_code)]
// i18n: migrated

use std::{ffi::OsString, path::PathBuf, process::ExitCode, sync::OnceLock};

/// The first argument that asks for the demo.
pub(crate) const FLAG: &str = "--demo";
/// Set only in the demo app: its profile folder.
const PROFILE: &str = "SHEPRD_DEMO_PROFILE";
/// The demo computer's name.
const HOST: &str = "demo-studio";
/// Variables the demo app keeps from the launcher's environment: the
/// language and log level, and what a Linux desktop needs to show a window
/// and notifications. No token, socket, or path of the person's.
const KEPT: [&str; 9] = [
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

/// What the demo app keeps running while it is open.
struct Active {
    _server: sheprd_demo::Server,
}

static ACTIVE: OnceLock<Active> = OnceLock::new();

/// Whether this process is the demo app.
pub(crate) fn active() -> bool {
    ACTIVE.get().is_some()
}

/// Handles `--demo` before anything else reads the environment: the
/// launcher starts the demo app and returns its exit status; the demo app
/// starts its core and returns `None` to open its window. Without the flag
/// this does nothing.
pub(crate) fn enter(args: &mut Vec<OsString>) -> Option<ExitCode> {
    if args.first().is_none_or(|arg| arg != FLAG) {
        return None;
    }
    args.remove(0);
    let result = match std::env::var_os(PROFILE) {
        None => launch().map(Some),
        Some(profile) => start(&Profile::new(PathBuf::from(profile))).map(|()| None),
    };
    result.unwrap_or_else(|error| {
        // i18n: data
        eprintln!("sheprd --demo: {error}");
        Some(ExitCode::FAILURE)
    })
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("no state directory: set HOME or XDG_STATE_HOME")]
    NoState,
    #[error("the demo profile {0} is not one the launcher made")]
    Profile(PathBuf),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Demo(#[from] sheprd_demo::Error),
}

/// One demo's folder and everything in it.
struct Profile {
    root: PathBuf,
}

impl Profile {
    fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn config_home(&self) -> PathBuf {
        self.root.join("config")
    }

    fn core_socket(&self) -> PathBuf {
        self.root.join("core.sock")
    }

    /// The demo app's whole environment, besides [`KEPT`].
    fn environment(&self) -> Vec<(&'static str, OsString)> {
        let path = |name: &str| self.root.join(name).into_os_string();
        let absent = path("herdr-absent.sock");
        vec![
            (PROFILE, self.root.clone().into_os_string()),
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
    fn create(&self) -> Result<(), Error> {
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
}

/// Starts the demo app in a new profile.
#[cfg(unix)]
fn launch() -> Result<ExitCode, Error> {
    let state = sheprd_client::local_path::state_dir().ok_or(Error::NoState)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let profile = Profile::new(
        state
            .join("demo")
            .join(format!("{stamp}-{}", std::process::id())),
    );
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
        .stdin(std::process::Stdio::null());
    command.spawn()?;
    // i18n: data
    println!("Started the Sheprd demo in {}", profile.root.display());
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(unix))]
fn launch() -> Result<ExitCode, Error> {
    Err(Error::Demo(sheprd_demo::Error::Unsupported))
}

/// Inside the demo app: seals it off and starts its core.
fn start(profile: &Profile) -> Result<(), Error> {
    // The core replaces a socket file at its path, so it must be the
    // profile's own, never one the person's environment named.
    let socket = profile.core_socket();
    if !profile.root.is_absolute()
        || !profile.root.join("projects").is_dir()
        || std::env::var_os("HC_SOCKET").as_deref() != Some(socket.as_os_str())
    {
        return Err(Error::Profile(profile.root.clone()));
    }
    sheprd_client::login_env::isolate();
    sheprd_credentials::seal_keyring();
    let journal = sheprd_demo::Journal::to_file(&profile.root.join("journal.jsonl"))?;
    let host = sheprd_demo::Host {
        name: HOST.to_owned(),
        projects: profile.root.join("projects"),
    };
    let server = sheprd_demo::Server::start(&host, &socket, journal)?;
    let _ = ACTIVE.set(Active { _server: server });
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_demo_environment_names_only_the_profile() {
        let profile = Profile::new(PathBuf::from("/state/demo/1"));
        for (name, value) in profile.environment() {
            let value = Path::new(&value);
            let inside = value.starts_with("/state/demo/1");
            let fixed = matches!(name, "HC_SESSION" | "PATH" | "SHELL");
            assert!(
                inside || fixed,
                "{name}={} leaves the profile",
                value.display()
            );
        }
        let names: Vec<_> = profile
            .environment()
            .iter()
            .map(|(name, _)| *name)
            .collect();
        for token in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
        ] {
            assert!(!names.contains(&token) && !KEPT.contains(&token));
        }
    }

    #[test]
    fn without_the_flag_nothing_happens() {
        let mut args = vec![OsString::from("--classic")];
        assert!(enter(&mut args).is_none());
        assert_eq!(args, [OsString::from("--classic")]);
    }

    #[test]
    fn a_profile_whose_socket_is_elsewhere_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::new(dir.path().to_owned());
        profile.create().unwrap();
        // This test process's HC_SOCKET is not the profile's.
        assert!(matches!(start(&profile), Err(Error::Profile(_))));
        assert!(!active());
    }
}
