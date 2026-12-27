//! Probing what Herdr / herdr-core / tmux installation a remote SSH host
//! offers without installing, upgrading, or starting anything.
use super::{
    CANDIDATES, Error, HostKeys, PROBE_TIMEOUT, SshFailure, calls::Origin, compatible, lines, mux,
    powershell, quote, run_reading_banner, run_with_stderr,
};
use crate::{Result, catalog::validate_target, session_socket};
use std::{path::Path, process::Stdio, time::Instant};

pub(super) const PROBE_CANDIDATE: &str = "herdr-probe:candidate";
pub(super) const PROBE_DONE: &str = "herdr-probe:done";
/// Printed by the probe when herdr-core is where its bridge looks.
pub(super) const PROBE_CORE: &str = "herdr-probe:core";

/// What a remote host offers for a saved SSH device, learned without
/// installing, upgrading, or starting anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostProbe {
    /// SSH could not run a command without prompting: unknown host key,
    /// password or passphrase authentication, or an unreachable host.
    SshFailed(SshFailure),
    /// No Herdr executable was found in the known install locations.
    Missing,
    /// Herdr is installed, but no copy speaks this client's endpoint protocol.
    Outdated,
    /// A compatible Herdr is installed and its server for the session is down.
    Stopped,
    /// A compatible Herdr server for the session is running.
    Running,
    /// No compatible Herdr 1, but herdr-core (Herdr 2) is installed, which
    /// is a whole setup of its own: the host's terminals run in its core.
    Core,
    /// The selected tmux backend is installed.
    Tmux,
}

/// Every candidate reports its client and server status, one block each, so
/// the choice between them stays with the same rules the bridge applies.
#[cfg(all(test, unix))]
pub(super) fn probe_command(session: &str) -> String {
    format!("/bin/sh -c {}", quote(&probe_script(session)))
}

/// The probe as a script for `/bin/sh -c`.
pub(crate) fn probe_script(session: &str) -> String {
    format!(
        r#"{CANDIDATES}
    if [ -n "$path" ] && [ -x "$path" ]; then
        status=$("$path" status client --json </dev/null) || continue
        server=$("$path" --session {session} status server --json </dev/null) || server=
        printf '%s\n%s\n%s\n' '{PROBE_CANDIDATE}' "$status" "$server"
    fi
done
{CORE_CANDIDATES}
    if [ -n "$path" ] && [ -x "$path" ]; then
        printf '%s\n' '{PROBE_CORE}'
        break
    fi
done
printf '%s\n' '{PROBE_DONE}'"#,
        CORE_CANDIDATES = crate::core_bridge::CANDIDATES,
        session = quote(session)
    )
}

/// Prefer an installed tmux when the user selected it for new terminals.
pub(crate) fn selected_probe_script(session: &str, tmux: bool) -> String {
    let herdr = probe_script(session);
    if !tmux {
        return herdr;
    }
    format!(
        r#"if PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin" command -v tmux >/dev/null 2>&1; then
    printf '%s\n' 'sheprd-probe:tmux' '{PROBE_DONE}'
    exit 0
fi
{herdr}"#
    )
}

/// `None` when the script never finished, so partial output is not mistaken
/// for a host without Herdr.
pub(crate) fn classify_probe(output: &[u8]) -> Option<HostProbe> {
    classify_probe_with(output, compatible)
}

/// [`classify_probe`] with the host's rule for a compatible client status.
pub(super) fn classify_probe_with(
    output: &[u8],
    compatible: impl Fn(&serde_json::Value) -> Option<bool>,
) -> Option<HostProbe> {
    // Each block holds one candidate's client status, then its server status.
    let mut blocks: Vec<Vec<serde_json::Value>> = Vec::new();
    let mut core = false;
    let mut tmux = false;
    for line in lines(output) {
        if line == PROBE_DONE.as_bytes() {
            let Some(statuses) = blocks
                .iter()
                .find(|statuses| statuses.iter().any(|s| compatible(s).is_some()))
            else {
                return Some(if tmux {
                    HostProbe::Tmux
                } else if core {
                    HostProbe::Core
                } else if blocks.is_empty() {
                    HostProbe::Missing
                } else {
                    HostProbe::Outdated
                });
            };
            let running = statuses
                .iter()
                .any(|s| s["running"].as_bool() == Some(true));
            return Some(if running {
                HostProbe::Running
            } else {
                HostProbe::Stopped
            });
        }
        if line == b"sheprd-probe:tmux" {
            tmux = true;
        } else if line == PROBE_CORE.as_bytes() {
            core = true;
        } else if line == PROBE_CANDIDATE.as_bytes() {
            blocks.push(Vec::new());
        } else if let (Some(block), Ok(status)) = (blocks.last_mut(), serde_json::from_slice(line))
        {
            block.push(status);
        }
    }
    None
}

/// Blocks for at most `PROBE_TIMEOUT`: call it from a background thread.
pub fn probe_host(target: &str, session: &str) -> Result<HostProbe> {
    probe_host_with(target, session, HostKeys::of(target))
}

/// [`probe_host`] checking host keys as `keys` says, for a host whose choice
/// is not saved yet. A host that stops for a Tailscale check is reported as
/// [`SshFailure::Tailscale`] within one poll, with the address that answers it.
pub fn probe_host_with(target: &str, session: &str, keys: HostKeys) -> Result<HostProbe> {
    probe_terminals(target, session, keys, false)
}

pub fn probe_terminals(
    target: &str,
    session: &str,
    keys: HostKeys,
    tmux: bool,
) -> Result<HostProbe> {
    validate_target(target)?;
    session_socket(Path::new(""), session)?;
    mux::clear_failure(target, keys);
    let script = selected_probe_script(session, tmux);
    let started = Instant::now();
    let deadline = started + PROBE_TIMEOUT;
    let (mut command, _channel) = match mux::command_with_keys(
        Origin::here(),
        target,
        keys,
        &format!("/bin/sh -c {}", quote(&script)),
        mux::Lane::Quick,
        deadline,
        || false,
    ) {
        Ok(pair) => pair,
        Err(crate::Error::Ssh(Error::Refused(failure))) => {
            return Ok(HostProbe::SshFailed(failure));
        }
        Err(error) => return Err(error),
    };
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or(Error::Timeout)?;
    // Stderr is read only to classify an `ssh` failure; its text is dropped.
    command.stderr(Stdio::piped());
    tracing::info!(category = "probe", "probing host");
    let (status, output, stderr) = match run_reading_banner(&mut command, remaining, || false) {
        Ok(result) => result,
        Err(crate::Error::Ssh(Error::Refused(SshFailure::Tailscale(check)))) => {
            tracing::warn!(
                category = "probe",
                ?check,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "host waits for a Tailscale check"
            );
            return Ok(HostProbe::SshFailed(SshFailure::Tailscale(check)));
        }
        Err(error) => {
            tracing::warn!(category = "probe", kind = ?error.kind(), elapsed_ms = started.elapsed().as_millis() as u64, "probe did not finish");
            return Err(error);
        }
    };
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if status.code() == Some(255) {
        let failure = SshFailure::classify(status.code(), &stderr);
        tracing::warn!(category = "probe", %status, ?failure, stderr_bytes = stderr.len(), elapsed_ms, "ssh failed during probe");
        return Ok(HostProbe::SshFailed(failure));
    }
    let probe = classify_probe(&output);
    if probe.is_none() && powershell::rejected_posix(status.code()) {
        tracing::info!(category = "probe", %status, "host cannot run /bin/sh; probing PowerShell");
        return probe_powershell_host(target, session, keys);
    }
    tracing::info!(
        category = "probe",
        %status,
        stdout_bytes = output.len(),
        candidates = output.split(|b| *b == b'\n').filter(|line| *line == PROBE_CANDIDATE.as_bytes()).count(),
        finished = output.split(|b| *b == b'\n').any(|line| line == PROBE_DONE.as_bytes()),
        ?probe,
        elapsed_ms,
        "probe finished"
    );
    probe.ok_or(Error::Closed.into())
}

/// [`probe_host`] for a host whose shell is `cmd.exe` or PowerShell.
fn probe_powershell_host(target: &str, session: &str, keys: HostKeys) -> Result<HostProbe> {
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let (mut command, _channel) = match mux::command_with_keys(
        Origin::here(),
        target,
        keys,
        &powershell::probe_command(session),
        mux::Lane::Quick,
        deadline,
        || false,
    ) {
        Ok(pair) => pair,
        Err(crate::Error::Ssh(Error::Refused(failure))) => {
            return Ok(HostProbe::SshFailed(failure));
        }
        Err(error) => return Err(error),
    };
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or(Error::Timeout)?;
    command.stderr(Stdio::piped());
    let (status, output, stderr) = run_with_stderr(&mut command, remaining, || false)?;
    if status.code() == Some(255) {
        return Ok(HostProbe::SshFailed(SshFailure::classify(
            status.code(),
            &stderr,
        )));
    }
    let probe = classify_probe_with(&output, powershell::compatible);
    tracing::info!(category = "probe", %status, ?probe, "PowerShell probe finished");
    probe.ok_or(Error::Closed.into())
}
