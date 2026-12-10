//! A saved SSH device's own GitHub CLI sign-in, read with `gh auth token`
//! on that device, so each device's pull requests are read with the account
//! signed in there rather than this computer's.
//!
//! As with this computer's GitHub CLI, the token is never saved: the store
//! keeps only the marker, and every load asks the device again over the same
//! bounded, noninteractive SSH as the pull request Git reads. The token
//! arrives on the SSH channel's output, never an argument, and stays in this
//! process's memory, never logged or forwarded.

use super::{Error, Profile, Result, parse, process_error, verify};
use crate::pull_request;
use secrecy::SecretString;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// What every script here starts with: no token from the environment, the
/// places package managers install `gh` on PATH, and a marker instead of a
/// failure when there is no `gh`.
const PREAMBLE: &str = "unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN GH_HOST GH_DEBUG; \
     PATH=\"$PATH:/opt/homebrew/bin:/usr/local/bin:/home/linuxbrew/.linuxbrew/bin:$HOME/.local/bin:/snap/bin\"; \
     command -v gh >/dev/null 2>&1 || { echo sheprd-gh-missing; exit 3; };";

/// Room for an SSH connection through a relay as well as `gh` itself.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Printed instead of a token when the device has no `gh` on its PATH.
const MISSING: &str = "sheprd-gh-missing";
/// Printed when a Mac's `gh` lists a github.com sign-in it cannot read: it
/// keeps the token in the login keychain, which SSH sessions cannot open.
const KEYCHAIN: &str = "sheprd-gh-keychain";

/// `gh auth token` for github.com on the device, under `/bin/sh` whatever
/// its login shell. A noninteractive SSH session's PATH often leaves out
/// where package managers install `gh`, so their usual places are added.
/// The environment's tokens are dropped so the answer is `gh`'s own saved
/// sign-in, as on this computer. A Mac whose `gh` lists a github.com
/// sign-in in `hosts.yml` but answers without a token is told apart.
pub(super) fn script() -> String {
    format!(
        "{PREAMBLE} \
         GH_PROMPT_DISABLED=1 NO_COLOR=1 gh auth token --hostname github.com && exit 0; \
         [ \"$(uname -s)\" = Darwin ] && grep -q '^github.com:' \
         \"${{GH_CONFIG_DIR:-${{XDG_CONFIG_HOME:-$HOME/.config}}/gh}}/hosts.yml\" 2>/dev/null \
         && echo {KEYCHAIN}; exit 1"
    )
}

/// The GitHub CLI's token for github.com on the saved SSH device `target`.
/// Blocks on SSH: call it from a background worker, and only after the user
/// chose that device's GitHub CLI sign-in.
pub fn token(target: &str) -> Result<SecretString> {
    if crate::transport::installed() {
        return Err(crate::Error::Authentication);
    }
    let deadline = Instant::now() + TIMEOUT;
    let (mut command, _channel) = sheprd_client::shared_script_command_until(
        target,
        &script(),
        sheprd_client::SshLane::Quick,
        deadline,
        || false,
    )
    .map_err(|error| Error::Process(Box::new(error.into())))?;
    let (ok, output) =
        pull_request::run_bytes(&mut command, deadline, &|| false, super::OUTPUT_LIMIT).map_err(
            |error| match process_error(error) {
                crate::Error::Cli(Error::Timeout) => Error::HostTimeout.into(),
                error => error,
            },
        )?;
    read(ok, &Zeroizing::new(output))
}

/// The device's GitHub CLI account, read with its token.
pub(crate) fn profile(target: &str) -> Result<Profile> {
    verify(token(target)?)
}

/// [`parse`], telling a device without `gh`, or with a sign-in SSH cannot
/// read, apart from one signed out.
pub(super) fn read(ok: bool, output: &[u8]) -> Result<SecretString> {
    let said = |marker: &str| {
        !ok && output
            .split(|byte| *byte == b'\n')
            .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == marker.as_bytes())
    };
    if said(MISSING) {
        return Err(Error::HostMissing.into());
    }
    if said(KEYCHAIN) {
        return Err(Error::HostKeychain.into());
    }
    parse(ok, output)
}

/// Signs the device's GitHub CLI in to github.com with GitHub's device
/// flow, for someone who is not at that device: `gh` prints a one-time
/// code ([`login_code`]) and waits until it is approved in any browser,
/// then saves the sign-in in its config file rather than the login
/// keychain, which SSH sessions cannot read on a Mac. `BROWSER=true` keeps
/// it from opening a browser on the device's own screen. Output includes
/// stderr, where `gh` writes the code.
pub fn login_script() -> String {
    format!(
        "{PREAMBLE} \
         BROWSER=true NO_COLOR=1 exec gh auth login --hostname github.com --git-protocol https \
         --web --insecure-storage --skip-ssh-key </dev/null 2>&1"
    )
}

/// The one-time code `gh auth login --web` printed, once it has: only on
/// the line where `gh` names it. The device chose it all the same, so the
/// page asks for GitHub's approval page to name GitHub CLI.
pub fn login_code(output: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(output);
    text.lines()
        .filter(|line| line.to_ascii_lowercase().contains("one-time code"))
        .flat_map(|line| line.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-')))
        .find(|word| {
            let bytes = word.as_bytes();
            bytes.len() == 9
                && bytes[4] == b'-'
                && bytes.iter().enumerate().all(|(index, byte)| {
                    index == 4 || byte.is_ascii_uppercase() || byte.is_ascii_digit()
                })
        })
        .map(str::to_owned)
}

/// Whether the device has no `gh` to sign in.
pub fn login_missing(output: &[u8]) -> bool {
    output
        .split(|byte| *byte == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == MISSING.as_bytes())
}
