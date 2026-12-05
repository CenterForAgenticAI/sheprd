//! `demo`: start, find, stop, and read demos, the second app with made-up
//! projects and agents (`docs/demo-mode-plan.md`).
use super::{Args, CliError, unknown};

/// The most journal entries `demo journal` prints.
pub const MAX_JOURNAL: usize = 10_000;
const DEFAULT_JOURNAL: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoCommand {
    /// Start a demo in a new profile.
    Start,
    /// Every demo profile and whether a demo runs in it.
    Status,
    /// Ask every running demo to quit.
    Stop,
    /// Stop every running demo and start a fresh one.
    Reset,
    /// The newest demo's last `lines` journal entries: what its requests
    /// would have done.
    Journal { lines: usize },
}

pub(super) fn demo(args: &mut Args) -> Result<DemoCommand, CliError> {
    let lines = args.number("--lines", 1..=MAX_JOURNAL)?;
    let Some(verb) = args.verb() else {
        return Ok(DemoCommand::Status);
    };
    let command = match verb.to_str() {
        Some("start") => DemoCommand::Start,
        Some("status") => DemoCommand::Status,
        Some("stop") => DemoCommand::Stop,
        Some("reset") => DemoCommand::Reset,
        Some("journal") => DemoCommand::Journal {
            lines: lines.unwrap_or(DEFAULT_JOURNAL),
        },
        _ => return Err(unknown("demo", verb)),
    };
    if lines.is_some() && !matches!(command, DemoCommand::Journal { .. }) {
        return Err(CliError::InvalidValue("--lines goes with demo journal"));
    }
    Ok(command)
}
