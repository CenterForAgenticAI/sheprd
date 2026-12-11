//! A brief for a chat on another host (an SSH, cloud, or WSL machine): its
//! file is copied there before the chat starts, as files dropped on a remote
//! chat are, once the host's `sheprd-acp` says it takes briefs. The program
//! deletes the copy once it has read it, as it does here.

use super::{Brief, Error};
use sheprd_client::{ConnectTarget, ScriptLimits};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

/// What the probe prints when the host's program takes briefs.
const TAKES_BRIEFS: &str = "takes-briefs";

/// A brief's file copied to the host a chat runs on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Copy {
    /// The host it was copied to, as the window saved it then.
    pub(crate) target: ConnectTarget,
    /// Its absolute path there.
    pub(crate) path: String,
}

impl Copy {
    /// Removes the copy of a brief no chat read. Blocking.
    pub(super) fn remove(&self) {
        let paths = std::slice::from_ref(&self.path);
        if let Err(error) = crate::core_terminals::files::cleanup(&self.target, paths) {
            tracing::warn!(%error, "A brief no chat read stays on its host");
        }
    }
}

/// The host script that prints [`TAKES_BRIEFS`] when the `sheprd-acp` a
/// chat there would run lists `option`, and nothing otherwise,
/// including when none is installed.
pub(super) fn probe_script(option: &str) -> String {
    format!(
        // i18n: data
        "( {} ) 2>/dev/null | grep -q -e {} && echo {TAKES_BRIEFS}; exit 0",
        crate::chat::remote_program_script("--help"),
        option,
    )
}

/// Whether the probe's output says the host's program takes briefs.
pub(super) fn takes_briefs(output: &[u8]) -> bool {
    String::from_utf8_lossy(output)
        .lines()
        .any(|line| line.trim() == TAKES_BRIEFS)
}

/// Blocking: copies `brief`'s file to `target`, once the program a chat
/// there runs says it takes briefs, and returns the brief naming the copy.
/// The local file goes once the copy arrived, unless it is the copy, as
/// for a WSL distribution, which reads this machine's files.
pub(crate) fn stage(
    brief: &Brief,
    target: &ConnectTarget,
    cancelled: &AtomicBool,
) -> Result<Brief, Error> {
    if !target.is_remote() || brief.copy.is_some() {
        return Err(Error::NotRemote);
    }
    let mut output = Vec::new();
    crate::chat::remote_route::with_command(
        target,
        &probe_script(brief.option()),
        cancelled,
        |command| {
            sheprd_client::run_script_command(
                command,
                std::io::empty(),
                &mut output,
                ScriptLimits {
                    idle: Duration::from_secs(30),
                    output: 1024,
                },
                cancelled,
            )
        },
    )
    .map_err(Error::Probe)?
    .map_err(|error| Error::Probe(std::io::Error::other(error)))?;
    if !takes_briefs(&output) {
        return Err(Error::HostUnsupported);
    }
    let paths = crate::core_terminals::files::upload(
        target,
        std::slice::from_ref(&brief.file),
        cancelled,
        |_, _| {},
    )
    .map_err(|error| Error::Copy(Arc::new(error)))?;
    let [path] = <[String; 1]>::try_from(paths).map_err(|_| Error::CopyPath)?;
    if !matches!(target, ConnectTarget::Wsl { .. })
        && let Err(error) = std::fs::remove_file(&brief.file)
    {
        tracing::warn!(%error, "A copied brief stays in the temporary folder");
    }
    Ok(Brief {
        copy: Some(Copy {
            target: target.clone(),
            path,
        }),
        ..brief.clone()
    })
}
