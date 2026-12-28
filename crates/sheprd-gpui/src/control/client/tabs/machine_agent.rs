//! `machine agent`, `exec`, and `screenshot`: what comes back from inside a
//! virtual Mac. `exec` prints as `cloud exec` does.
use super::{Machines, Output, rejected, unexpected};
use crate::{
    cli::control::ExecCommand,
    control::{
        ErrorCode,
        client::hosts::exec,
        protocol::{
            Response,
            tabs::{MAX_MACHINE_TYPE_CHARS, MachineAgentInfo, Reply, TabOp},
        },
    },
};
use std::{
    io::{IsTerminal as _, Read},
    path::Path,
};

pub(super) fn agent(name: String, on: &Machines) -> crate::Result<Output> {
    let op = TabOp::MachineAgent { name: name.clone() };
    match on.call(op)? {
        Response::Tab {
            reply: Reply::MachineAgent(info),
        } => Output::data(describe(&name, &info), &info),
        response => Err(unexpected(response)),
    }
}

/// What the agent reports, for a person.
pub(super) fn describe(name: &str, info: &MachineAgentInfo) -> String {
    let allowed = |allowed: bool| {
        if allowed {
            "allowed"
        } else {
            "not allowed yet"
        }
    };
    format!(
        "Sheprd Agent {} answers in {name}\n\
         Screen: {}x{} pixels ({}x), the unit `machine click` takes\n\
         Accessibility (click, type, key): {}\n\
         Screen Recording (screenshot): {}",
        info.version,
        info.width,
        info.height,
        info.scale,
        allowed(info.accessibility),
        allowed(info.screen_recording),
    ) // i18n: data
}

pub(super) fn exec(command: ExecCommand, on: &Machines) -> crate::Result<Output> {
    let op = TabOp::MachineExec {
        name: command.device,
        command: command.command,
        cwd: command.cwd,
        wait_seconds: command.timeout,
    };
    match on.call(op)? {
        Response::Tab {
            reply: Reply::MachineExec(info),
        } => exec::output(&info),
        response => Err(unexpected(response)),
    }
}

/// The app writes the picture, so the path is made absolute here, where the
/// caller's working directory is known.
pub(super) fn screenshot(name: String, path: &Path, on: &Machines) -> crate::Result<Output> {
    let path = std::path::absolute(path)?;
    let path = path
        .to_str()
        .ok_or(crate::Error::InvalidLocalPage)?
        .to_owned();
    match on.call(TabOp::MachineScreenshot { name, path })? {
        Response::Tab {
            reply: reply @ Reply::MachineScreenshot { .. },
        } => {
            let text = match &reply {
                Reply::MachineScreenshot {
                    path,
                    width,
                    height,
                } => format!("Saved {path} ({width}x{height})"), // i18n: data
                _ => String::new(),
            };
            Output::data(text, &reply)
        }
        response => Err(unexpected(response)),
    }
}

/// The text piped in for `machine type --stdin`. A terminal is refused: what
/// is typed there would be shown on screen, and a command waiting on it
/// would look stuck.
pub(super) fn piped_text() -> crate::Result<String> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(rejected(
            ErrorCode::InvalidRequest,
            "Pipe the text in: machine type --stdin reads standard input only from a pipe",
        ));
    }
    read_text(stdin.lock())
}

/// The text in `input` as it is, a last line ending included. Nothing here
/// repeats it, as it may be a secret.
fn read_text(input: impl Read) -> crate::Result<String> {
    let invalid = |message: String| rejected(ErrorCode::InvalidRequest, message);
    // Characters, which the app counts, take at most 4 bytes each.
    let most = MAX_MACHINE_TYPE_CHARS * 4;
    let mut bytes = Vec::new();
    input
        .take(u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| invalid(format!("Could not read standard input: {error}")))?;
    // Before UTF-8, which the cut may split a character of.
    if bytes.len() > most {
        return Err(invalid(too_long()));
    }
    let text =
        String::from_utf8(bytes).map_err(|_| invalid("The piped text is not UTF-8".to_owned()))?;
    if text.is_empty() {
        return Err(invalid("The piped text is empty".to_owned()));
    }
    if text.chars().count() > MAX_MACHINE_TYPE_CHARS {
        return Err(invalid(too_long()));
    }
    Ok(text)
}

fn too_long() -> String {
    format!("type takes at most {MAX_MACHINE_TYPE_CHARS} characters at once")
}

pub(super) fn wait(name: String, wait_seconds: u64, on: &Machines) -> crate::Result<Output> {
    match on.call(TabOp::MachineWait {
        name: name.clone(),
        wait_seconds,
    })? {
        Response::Tab {
            reply: reply @ Reply::MachineWait { .. },
        } => {
            let text = match &reply {
                Reply::MachineWait {
                    width,
                    height,
                    elapsed_ms,
                    ..
                } => format!("Screen of {name} settled after {elapsed_ms} ms ({width}x{height})"), // i18n: data
                _ => String::new(),
            };
            Output::data(text, &reply)
        }
        response => Err(unexpected(response)),
    }
}

/// Wait in the CLI process, never on the app thread. Progress stays on
/// stderr so --json retains one machine-readable result on stdout.
pub(super) fn claim(name: String, wait: u64, on: &Machines) -> crate::Result<Output> {
    use crate::control::protocol::ErrorCode;
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(wait);
    loop {
        match on.act(TabOp::MachineClaim { name: name.clone() }) {
            Err(crate::Error::Control(crate::control::Error::Rejected {
                code: ErrorCode::Busy,
                ref message,
            })) if Instant::now() < deadline => {
                eprintln!("Waiting for an available macOS VM: {message}");
                std::thread::sleep(
                    Duration::from_secs(5).min(deadline.saturating_duration_since(Instant::now())),
                );
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests;
