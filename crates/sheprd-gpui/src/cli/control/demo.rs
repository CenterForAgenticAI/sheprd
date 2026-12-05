//! `demo`: start, find, stop, and read demos, the second app with made-up
//! projects and agents (`docs/demo-mode-plan.md`), and pair a phone with one.
use super::{Args, CliError, unknown};
use crate::demo::phone::{Reach, Target};

/// The most journal entries `demo journal` prints.
pub const MAX_JOURNAL: usize = 10_000;
const DEFAULT_JOURNAL: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemoCommand {
    /// Start a demo of `preset` in a new profile, showing on phones as
    /// `phone` says.
    Start {
        preset: sheprd_demo::Preset,
        phone: Option<Reach>,
    },
    /// Every demo profile and whether a demo runs in it.
    Status,
    /// Ask every running demo to quit.
    Stop,
    /// Stop every running demo and start a fresh one of `preset`, else of
    /// the newest demo's, on phones as `phone` says, else as it did.
    Reset {
        preset: Option<sheprd_demo::Preset>,
        phone: Option<Reach>,
    },
    /// The newest demo's last `lines` journal entries: what its requests
    /// would have done.
    Journal { lines: usize },
    /// A pairing link for the newest demo that shows on phones, approved
    /// once the phone at `target` claims it.
    Pair { target: Target },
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
    let lan = args.flag("--lan");
    let phone = match (args.flag("--phone") || lan, lan) {
        (false, _) => None,
        (true, false) => Some(Reach::ThisComputer),
        (true, true) => Some(Reach::Network),
    };
    let targets = [
        (args.flag("--simulator"), Target::Simulator),
        (args.flag("--emulator"), Target::Emulator),
        (args.flag("--device"), Target::Device),
    ];
    let mut named = targets
        .iter()
        .filter(|(given, _)| *given)
        .map(|(_, target)| *target);
    let target = named.next();
    if named.next().is_some() {
        return Err(CliError::InvalidValue(
            "one of --simulator, --emulator, or --device",
        ));
    }
    let Some(verb) = args.verb() else {
        return Ok(DemoCommand::Status);
    };
    let command = match verb.to_str() {
        Some("start") => DemoCommand::Start {
            preset: preset.unwrap_or_default(),
            phone,
        },
        Some("status") => DemoCommand::Status,
        Some("stop") => DemoCommand::Stop,
        Some("reset") => DemoCommand::Reset { preset, phone },
        Some("journal") => DemoCommand::Journal {
            lines: lines.unwrap_or(DEFAULT_JOURNAL),
        },
        Some("pair") => DemoCommand::Pair {
            target: target.unwrap_or(Target::Simulator),
        },
        _ => return Err(unknown("demo", verb)),
    };
    let starts = matches!(
        command,
        DemoCommand::Start { .. } | DemoCommand::Reset { .. }
    );
    if lines.is_some() && !matches!(command, DemoCommand::Journal { .. }) {
        return Err(CliError::InvalidValue("--lines goes with demo journal"));
    }
    if (preset.is_some() || phone.is_some()) && !starts {
        return Err(CliError::InvalidValue(
            "--preset, --phone, and --lan go with demo start and demo reset",
        ));
    }
    if target.is_some() && !matches!(command, DemoCommand::Pair { .. }) {
        return Err(CliError::InvalidValue(
            "--simulator, --emulator, and --device go with demo pair",
        ));
    }
    Ok(command)
}
