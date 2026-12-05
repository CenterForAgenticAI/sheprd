//! pi without an ACP adapter. `pi --mode rpc` speaks JSON lines on its
//! standard input and output, documented in pi's `docs/rpc.md`, and this
//! module translates between them and the session's ACP. pi has no tool
//! approval of its own; an extension's questions become permission
//! requests.

mod bridge;
mod extension;
mod long;
mod tools;

use std::{ffi::OsString, path::Path};

use crate::harness::{Reach, Translated};

/// The program this module starts.
pub(crate) const PROGRAM: &str = "pi";

/// Writes the extension Sheprd's chats load into pi, returning its path.
pub(crate) fn extension() -> Option<std::path::PathBuf> {
    extension::install()
}

/// The arguments that start pi's RPC mode with Sheprd's `extension`,
/// continuing session `load` when set.
pub(crate) fn args(load: Option<&str>, extension: Option<&Path>) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["--mode".into(), "rpc".into()];
    if let Some(extension) = extension {
        args.push("--extension".into());
        args.push(extension.into());
    }
    if let Some(session) = load {
        args.push("--session".into());
        args.push(session.into());
    }
    args
}

/// How the session reaches `pi --mode rpc`.
pub(crate) fn reach() -> Box<dyn Reach> {
    Box::new(Translated(bridge::Bridge::default()))
}
