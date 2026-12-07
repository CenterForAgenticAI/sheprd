//! Local system text-to-speech fallback for voice replies: `/usr/bin/say` on
//! macOS, and `spd-say`, `espeak-ng`, or `espeak` on Linux when installed on
//! `PATH`. Always invoked from a background worker with clean cancellation.

use std::io;
#[cfg(any(target_os = "linux", all(test, unix)))]
use std::{borrow::Cow, ffi::OsStr, path::Path};
#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
const POLL: Duration = Duration::from_millis(10);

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
    pub(super) fn speak(&self, text: &str, cancelled: impl Fn() -> bool) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            // Text on standard input, so a piece starting with "-" is not an option.
            run_child(
                sheprd_client::new_command(&self.program),
                Some(text),
                cancelled,
            )
        }
        #[cfg(target_os = "linux")]
        {
            self.linux.speak(text, cancelled)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (text, cancelled);
            Ok(())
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

    /// Fixed arguments placed before the spoken text. Every engine ends with
    /// `--` so untrusted agent text starting with `-` is never treated as a flag.
    const fn prefix_args(self) -> &'static [&'static str] {
        match self {
            Self::SpdSay => &["--wait", "--"],
            Self::EspeakNg | Self::Espeak => &["--"],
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

    fn build_command(&self, text: &str) -> Command {
        let mut command = sheprd_client::new_command(&self.program);
        command.args(self.engine.prefix_args()).arg(text);
        command
    }

    fn speak(&self, text: &str, cancelled: impl Fn() -> bool) -> io::Result<()> {
        // Strip NUL bytes so untrusted text never fails execve argv validation.
        let clean: Cow<'_, str> = if text.contains('\0') {
            Cow::Owned(text.replace('\0', ""))
        } else {
            Cow::Borrowed(text)
        };
        if clean.is_empty() {
            return Ok(());
        }
        run_child(self.build_command(&clean), None, cancelled)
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

/// Runs `command` with optional stdin text, killing and reaping the child as
/// soon as `cancelled` turns true.
#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
fn run_child(
    mut command: Command,
    stdin_text: Option<&str>,
    cancelled: impl Fn() -> bool,
) -> io::Result<()> {
    if cancelled() {
        return Ok(());
    }
    command
        .stdin(if stdin_text.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn()?;
    let written = match (stdin_text, child.stdin.take()) {
        (Some(text), Some(mut input)) => input.write_all(text.as_bytes()),
        _ => Ok(()),
    };
    loop {
        if written.is_err() || cancelled() {
            let _ = child.kill();
            child.wait()?;
            return if cancelled() { Ok(()) } else { written };
        }
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
