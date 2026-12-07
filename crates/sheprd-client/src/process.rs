//! Every child process the client and app start, built in one place.
//!
//! On Windows the app usually runs with a hidden console (its launcher starts
//! it that way), but started any other way, such as from Explorer, it may have
//! none, and a console child (git, ssh, `wsl.exe`, a shell) started from a
//! process without one gets a console window of its own. Creating every child
//! without a window means a background `git status` never flashes one,
//! however the app started. Building every command here keeps that flag from
//! being forgotten; clippy's `disallowed_methods` rejects `Command::new`
//! anywhere else.

use std::{ffi::OsStr, path::PathBuf, process::Command, sync::OnceLock};

/// The only programs this process may start, once sealed.
static SEALED: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// What a sealed process's other commands run instead: a program that does
/// not exist, so starting one fails as a missing tool's would.
const SEALED_OUT: &str = "/nonexistent/sheprd-sealed-process-starts-nothing";

/// From now on, lets this process start only the programs in `allowed`, by
/// their exact paths: every other command fails to start, as if its tool
/// were not installed. Sheprd's demo seals itself, so no feature runs Git,
/// SSH, a shell, or an agent there. False when already sealed.
pub fn seal_commands(allowed: Vec<PathBuf>) -> bool {
    SEALED.set(allowed).is_ok()
}

/// `CreateProcess` flag: the child gets a console with no window. Setting
/// other flags with `creation_flags` replaces this one, so include it.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `program`, else [`SEALED_OUT`] when the process is sealed to `allowed`
/// and it is not one of them.
fn sealed<'a>(program: &'a OsStr, allowed: Option<&[PathBuf]>) -> &'a OsStr {
    match allowed {
        Some(allowed) if !allowed.iter().any(|path| path.as_os_str() == program) => {
            tracing::debug!(program = %program.to_string_lossy(), "A sealed process starts no other program");
            OsStr::new(SEALED_OUT)
        }
        _ => program,
    }
}

/// A command for `program` that never opens a window of its own on Windows.
/// Elsewhere it is `Command::new`.
#[allow(clippy::disallowed_methods)]
pub fn new_command(program: impl AsRef<OsStr>) -> Command {
    let program = sealed(program.as_ref(), SEALED.get().map(Vec::as_slice));
    #[cfg(windows)]
    {
        let mut command = Command::new(program);
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        command
    }
    #[cfg(not(windows))]
    Command::new(program)
}

#[cfg(test)]
mod tests;
