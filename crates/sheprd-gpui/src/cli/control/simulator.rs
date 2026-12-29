//! CLI parsing for `sheprd simulator list|open|stop`.
use super::{Args, CliError, Placement, unknown};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SimulatorCommand {
    List,
    /// Show each device, or the only running one when none is named.
    Open {
        devices: Vec<String>,
        focus: bool,
        placement: Placement,
    },
    /// Stop showing the devices named, or with none every one.
    Stop {
        devices: Vec<String>,
    },
}

/// More tabs than this at once is a mistake, not a comparison.
const MAX_DEVICES: usize = 4;

fn devices(args: &mut Args) -> Result<Vec<String>, CliError> {
    let mut devices = Vec::new();
    while let Some(device) = args.optional_text()? {
        if !devices.contains(&device) {
            devices.push(device);
        }
    }
    if devices.len() > MAX_DEVICES {
        return Err(CliError::InvalidValue("DEVICE (at most 4)"));
    }
    Ok(devices)
}

pub(super) fn simulator(args: &mut Args) -> Result<SimulatorCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(SimulatorCommand::List);
    };
    match verb.to_str() {
        Some("list") => Ok(SimulatorCommand::List),
        Some("open") => {
            let focus = args.flag("--focus");
            let placement = if args.flag("--beside") {
                Placement::Beside
            } else {
                Placement::Tab
            };
            Ok(SimulatorCommand::Open {
                devices: devices(args)?,
                focus,
                placement,
            })
        }
        Some("stop") => {
            let all = args.flag("--all");
            let devices = devices(args)?;
            // Stopping everything is said, never the result of a lost name.
            if all != devices.is_empty() {
                return Err(CliError::InvalidValue("DEVICE or --all"));
            }
            Ok(SimulatorCommand::Stop { devices })
        }
        _ => Err(unknown("simulator", verb)),
    }
}
