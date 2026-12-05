//! `demo`: start, find, stop, and read demos, the second app with made-up
//! projects and agents (`docs/demo-mode-plan.md`).
use super::{Args, CliError, unknown};

/// The most journal entries `demo journal` prints.
pub const MAX_JOURNAL: usize = 10_000;
const DEFAULT_JOURNAL: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoCommand {
    /// Start a demo of `preset` in a new profile.
    Start { preset: sheprd_demo::Preset },
    /// Every demo profile and whether a demo runs in it.
    Status,
    /// Ask every running demo to quit.
    Stop,
    /// Stop every running demo and start a fresh one of `preset`, else of
    /// the newest demo's.
    Reset { preset: Option<sheprd_demo::Preset> },
    /// The newest demo's last `lines` journal entries: what its requests
    /// would have done.
    Journal { lines: usize },
}

pub(super) fn demo(args: &mut Args) -> Result<DemoCommand, CliError> {
    let lines = args.number("--lines", 1..=MAX_JOURNAL)?;
    let preset = match args.text_option("--preset")? {
        Some(name) => Some(
            sheprd_demo::Preset::parse(&name)
                .ok_or(CliError::InvalidValue("--preset starter|team|warrior"))?,
        ),
        None => None,
    };
    let Some(verb) = args.verb() else {
        return Ok(DemoCommand::Status);
    };
    let command = match verb.to_str() {
        Some("start") => DemoCommand::Start {
            preset: preset.unwrap_or_default(),
        },
        Some("status") => DemoCommand::Status,
        Some("stop") => DemoCommand::Stop,
        Some("reset") => DemoCommand::Reset { preset },
        Some("journal") => DemoCommand::Journal {
            lines: lines.unwrap_or(DEFAULT_JOURNAL),
        },
        _ => return Err(unknown("demo", verb)),
    };
    if lines.is_some() && !matches!(command, DemoCommand::Journal { .. }) {
        return Err(CliError::InvalidValue("--lines goes with demo journal"));
    }
    if preset.is_some()
        && !matches!(
            command,
            DemoCommand::Start { .. } | DemoCommand::Reset { .. }
        )
    {
        return Err(CliError::InvalidValue(
            "--preset goes with demo start and demo reset",
        ));
    }
    Ok(command)
}
