//! pi without an ACP adapter. `pi --mode rpc` speaks JSON lines on its
//! standard input and output, documented in pi's `docs/rpc.md`, and this
//! module translates between them and the session's ACP. pi has no tool
//! approval of its own; an extension's questions become permission
//! requests. A chat starts `pi`, or the pi-family program
//! `SHEPRD_PI_PROGRAM` selects (Pi-Bolt, pig), falling back to the others
//! when one is not installed.

mod bridge;
mod extension;
mod long;
#[cfg(test)]
mod tests;
mod tools;

use std::{ffi::OsString, path::Path};

use sheprd_chat_protocol::PiProgram;

use crate::harness::{Reach, Translated};

/// The pi program choice a chat's environment carries, when it names a
/// known program.
pub(crate) fn selected() -> Option<PiProgram> {
    selection_from(std::env::var_os(sheprd_chat_protocol::PI_PROGRAM_ENV).as_deref())
}

/// The choice an environment value names, when it is a known program.
pub(crate) fn selection_from(value: Option<&std::ffi::OsStr>) -> Option<PiProgram> {
    value
        .and_then(|value| value.to_str())
        .and_then(PiProgram::from_name)
}

/// The programs a Pi chat starts, most preferred first: the selection when
/// it names one, then the rest in table order, `pi` first. The first one
/// found on the search path starts.
pub(crate) fn programs(selection: Option<PiProgram>) -> Vec<&'static str> {
    let mut programs = sheprd_chat_protocol::Agent::Pi
        .entry()
        .map(|entry| entry.native_programs().to_vec())
        .unwrap_or_default();
    if let Some(selected) = selection {
        programs.retain(|name| *name != selected.name());
        programs.insert(0, selected.name());
    }
    programs
}

/// The program of [`programs`] that starts: the first one on `path`.
pub(crate) fn installed(
    selection: Option<PiProgram>,
    path: Option<&std::ffi::OsStr>,
) -> Option<PiProgram> {
    programs(selection)
        .into_iter()
        .find(|program| crate::agents::find_program(program, path).is_some())
        .and_then(PiProgram::from_name)
}

/// Carries the chat's stdio MCP servers to `sheprd-mcp.js`, which removes it
/// from `process.env` as soon as it loads.
pub(crate) const MCP_SERVERS_ENV: &str = "SHEPRD_PI_MCP_SERVERS";

/// Writes the image-pruning extension Sheprd's chats load into pi, returning
/// its path.
pub(crate) fn extension() -> Option<std::path::PathBuf> {
    extension::install()
}

/// Writes the MCP-server extension Sheprd's chats load into pi, returning its
/// path.
pub(crate) fn mcp_extension() -> Option<std::path::PathBuf> {
    extension::install_mcp()
}

/// The arguments that start a pi-family program's RPC mode with Sheprd's
/// `extensions`, continuing session `load` when set.
pub(crate) fn args(load: Option<&str>, extensions: &[&Path]) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["--mode".into(), "rpc".into()];
    for extension in extensions {
        args.push("--extension".into());
        args.push(extension.into());
    }
    if let Some(session) = load {
        args.push("--session".into());
        args.push(session.into());
    }
    args
}

/// Arguments, environment, and whether `servers` were attached for a pi-family
/// program's RPC mode, continuing session `load` when set.
pub(crate) fn launch(
    load: Option<&str>,
    servers: &[crate::mcp::Server],
) -> (Vec<OsString>, Vec<(&'static str, String)>, bool) {
    let images = extension();
    let mcp = (!servers.is_empty()).then(mcp_extension).flatten();
    let mut extensions = Vec::new();
    if let Some(path) = images.as_deref() {
        extensions.push(path);
    }
    let mut env = Vec::new();
    let given = if let Some(path) = mcp.as_deref() {
        extensions.push(path);
        env.push((MCP_SERVERS_ENV, crate::mcp::pi_config(servers)));
        true
    } else {
        false
    };
    (args(load, &extensions), env, given)
}

/// How the session reaches `pi --mode rpc`.
pub(crate) fn reach() -> Box<dyn Reach> {
    Box::new(Translated(bridge::Bridge::default()))
}
