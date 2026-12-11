//! Commits signed on a paired device (`docs/remote-signing-plan.md`). When
//! one is enrolled on this computer, the agent's Git is told, through its
//! environment alone, to sign with `sheprd-remote-control`. The person's own
//! configuration is never edited, and still decides whether commits are
//! signed at all: turning that on here would ask for every throwaway
//! repository a test suite makes.

use std::path::{Path, PathBuf};

/// What the agent is told when a device signs for it.
pub(crate) const GUIDE: &str = "\
Commits and tags you sign here are signed by the person on a paired device, not with a \
hardware key on this computer. Run plain `git commit` (not `-a`, which locks the index while \
it waits) in the background or with a limit over 10 minutes, one at a time, and do not turn \
signing off. If nobody answers in 10 minutes, the commit is made unsigned: push it as usual \
and say so. If it fails because the signature was denied, stop and ask the person. This \
replaces any other note about signing and hardware keys; pushes still go over HTTPS.\n";

/// Sheprd's program that runs as `gpg.ssh.program`.
const HELPER: &str = "sheprd-remote-control";

/// Where signing for this computer is set up, if a device is enrolled.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Signing {
    helper: String,
    state: String,
}

impl Signing {
    /// `None` without an enrolled device, or the helper beside this program.
    pub(crate) fn find() -> Option<Self> {
        // The helper stands in for `ssh-keygen` on Git's own pipes, which
        // the Windows daemon, built without a console, cannot.
        if cfg!(windows) {
            return None;
        }
        let state = sheprd_client::local_path::state_dir()?.join("remote");
        let program = std::env::current_exe().ok()?;
        Self::at(program.parent()?, state)
    }

    fn at(beside: &Path, state: PathBuf) -> Option<Self> {
        let helper = beside.join(HELPER);
        // The daemon keeps this file only while a device can sign.
        let enrolled = state.join("signing").join("keys.json").is_file();
        (enrolled && helper.is_file()).then_some(Self {
            helper: helper.into_os_string().into_string().ok()?,
            state: state.into_os_string().into_string().ok()?,
        })
    }

    /// The agent's variables, its Git settings after any in `given`, the
    /// `GIT_CONFIG_PARAMETERS` it would inherit: what `git -c` itself sets.
    /// Not `GIT_CONFIG_KEY_N`: some agents keep variables named like a key
    /// from their commands, and Git then refuses to run at all.
    ///
    /// `earlier` is the `SHEPRD_SIGNING_CONFIG` it would inherit, from a
    /// signing chat whose command started this one: left in `given`, the
    /// helper would take itself for the person's own program, without end.
    pub(crate) fn env(
        &self,
        given: Option<String>,
        earlier: Option<String>,
    ) -> Vec<(&'static str, String)> {
        let settings = [
            "gpg.format=ssh".to_owned(),
            format!("gpg.ssh.program={}", self.helper),
            format!("gpg.ssh.defaultKeyCommand=\"{}\" signing-key", self.helper),
        ]
        .map(|setting| format!("'{}'", setting.replace('\'', "'\\''")))
        .join(" ");
        let given = match earlier.filter(|earlier| !earlier.is_empty()) {
            Some(earlier) => given.map(|given| given.replace(&earlier, "")),
            None => given,
        };
        let all = match given.as_deref().map(str::trim) {
            Some(given) if !given.is_empty() => format!("{given} {settings}"),
            _ => settings.clone(),
        };
        vec![
            ("GIT_CONFIG_PARAMETERS", all),
            // What the helper leaves out to read the person's own settings.
            ("SHEPRD_SIGNING_CONFIG", settings),
            ("SHEPRD_SIGNING_STATE", self.state.clone()),
        ]
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
