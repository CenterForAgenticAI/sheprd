//! Local system text-to-speech fallback for voice replies: `/usr/bin/say` on
//! macOS, and `spd-say`, `espeak-ng`, or `espeak` on Linux when installed on
//! `PATH`. Spoken text is passed over stdin (never argv or a shell) and run on
//! a background worker with clean cancellation.

#[cfg(any(target_os = "linux", all(test, unix)))]
use std::{ffi::OsStr, path::Path};
#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
use std::{
    io::{self, Write},
    path::PathBuf,
    process::{Command, ExitStatus, Stdio},
    time::Duration,
};

#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
const POLL: Duration = Duration::from_millis(10);

/// Failure starting or running the local system speech synthesizer.
#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
    #[error("System speech failed: {0}")]
    Io(#[from] io::Error),
    #[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
    #[error("System speech exited with {0}")]
    Exit(ExitStatus),
    #[cfg(not(any(target_os = "macos", target_os = "linux", all(test, unix))))]
    #[error("System speech is unavailable on this platform")]
    Unsupported,
}

/// Local system speech synthesizer chosen for the current platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SystemVoice {
    #[cfg(target_os = "macos")]
    program: PathBuf,
    #[cfg(target_os = "linux")]
    linux: LinuxVoice,
}

impl SystemVoice {
    /// Detects an available local TTS synthesizer for this platform, returning
    /// `None` when none is available so replies fall back cleanly to silence.
    /// Blocking on Unix when resolving the login `PATH`: call off the UI thread.
    pub(super) fn detect() -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            Some(Self {
                program: PathBuf::from("/usr/bin/say"),
            })
        }
        #[cfg(target_os = "linux")]
        {
            let path = crate::login_env::path().or_else(|| std::env::var_os("PATH"));
            LinuxVoice::detect_in_path(path.as_deref()).map(|linux| Self { linux })
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            None
        }
    }

    /// Reads `text` aloud with the detected system synthesizer, killing the
    /// child process as soon as `cancelled` becomes true.
    pub(super) fn speak(&self, text: &str, cancelled: impl Fn() -> bool) -> Result<(), Error> {
        #[cfg(target_os = "macos")]
        {
            if text.is_empty() {
                return Ok(());
            }
            // Text on standard input, so a piece starting with "-" is not an option
            // and spoken text never appears in process arguments.
            run_child(sheprd_client::new_command(&self.program), text, cancelled)
        }
        #[cfg(target_os = "linux")]
        {
            self.linux.speak(text, cancelled)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (text, cancelled);
            Err(Error::Unsupported)
        }
    }
}

/// Supported Linux local TTS binaries, ordered by preference.
#[cfg(any(target_os = "linux", all(test, unix)))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinuxEngine {
    SpdSay,
    EspeakNg,
    Espeak,
}

#[cfg(any(target_os = "linux", all(test, unix)))]
impl LinuxEngine {
    const PREFERENCE: [Self; 3] = [Self::SpdSay, Self::EspeakNg, Self::Espeak];

    const fn binary_name(self) -> &'static str {
        match self {
            Self::SpdSay => "spd-say",
            Self::EspeakNg => "espeak-ng",
            Self::Espeak => "espeak",
        }
    }

    /// Fixed flags instructing each engine to read text from stdin rather than
    /// argv, keeping spoken replies out of `/proc/<pid>/cmdline` and immune to
    /// option parsing.
    const fn stdin_args(self) -> &'static [&'static str] {
        match self {
            Self::SpdSay => &["--wait", "--pipe-mode"],
            Self::EspeakNg | Self::Espeak => &["--stdin"],
        }
    }

    /// Formats `text` for this engine's stdin stream.
    fn format_stdin(self, text: &str) -> String {
        let mut clean = text.replace('\0', "");
        match self {
            Self::SpdSay => {
                // `spd-say --pipe-mode` reads line by line and treats lines
                // beginning with `!-!` as SSIP commands. Flatten newlines into
                // spaces, neutralize any leading `!-!`, and end with `\n`.
                clean = clean.replace(['\r', '\n'], " ");
                if clean.trim().is_empty() {
                    return String::new();
                }
                if clean.starts_with("!-!") {
                    clean.insert(0, ' ');
                }
                clean.push('\n');
                clean
            }
            Self::EspeakNg | Self::Espeak => clean,
        }
    }
}

/// A resolved Linux TTS executable on `PATH`.
#[cfg(any(target_os = "linux", all(test, unix)))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct LinuxVoice {
    program: PathBuf,
    engine: LinuxEngine,
}

#[cfg(any(target_os = "linux", all(test, unix)))]
impl LinuxVoice {
    /// Finds the highest-priority runnable TTS binary across `path`.
    fn detect_in_path(path: Option<&OsStr>) -> Option<Self> {
        let dirs: Vec<PathBuf> = path
            .into_iter()
            .flat_map(std::env::split_paths)
            .filter(|dir| dir.is_absolute())
            .collect();
        for engine in LinuxEngine::PREFERENCE {
            if let Some(program) = dirs
                .iter()
                .map(|dir| dir.join(engine.binary_name()))
                .find(|candidate| runnable(candidate))
            {
                return Some(Self { program, engine });
            }
        }
        None
    }

    fn build_command(&self) -> Command {
        let mut command = sheprd_client::new_command(&self.program);
        command.args(self.engine.stdin_args());
        command
    }

    fn speak(&self, text: &str, cancelled: impl Fn() -> bool) -> Result<(), Error> {
        let payload = self.engine.format_stdin(text);
        if payload.is_empty() {
            return Ok(());
        }
        run_child(self.build_command(), &payload, cancelled)
    }
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn runnable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

/// Runs `command` with `stdin_text` piped to standard input, killing and
/// reaping the child as soon as `cancelled` turns true and reporting non-zero
/// exit statuses.
#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
fn run_child(
    mut command: Command,
    stdin_text: &str,
    cancelled: impl Fn() -> bool,
) -> Result<(), Error> {
    if cancelled() {
        return Ok(());
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn()?;
    let written = match child.stdin.take() {
        Some(mut input) => input.write_all(stdin_text.as_bytes()),
        None => Ok(()),
    };
    if let Err(err) = written {
        if cancelled() {
            let _ = child.kill();
            child.wait()?;
            return Ok(());
        }
        if let Some(status) = child.try_wait()?
            && !status.success()
        {
            return Err(Error::Exit(status));
        }
        let _ = child.kill();
        let status = child.wait()?;
        return if !status.success() && err.kind() == io::ErrorKind::BrokenPipe {
            Err(Error::Exit(status))
        } else {
            Err(Error::Io(err))
        };
    }
    loop {
        if cancelled() {
            let _ = child.kill();
            child.wait()?;
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            return if status.success() || cancelled() {
                Ok(())
            } else {
                Err(Error::Exit(status))
            };
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
