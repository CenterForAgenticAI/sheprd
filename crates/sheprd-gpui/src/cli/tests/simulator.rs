use super::*;
use control::{ControlCommand, Placement, SimulatorCommand};

fn command(args: &[&str]) -> Result<ControlCommand, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => invocation.command,
        mode => panic!("not a control command: {mode:?}"),
    })
}

#[test]
fn open_takes_several_devices_once_each_and_stays_in_the_background() {
    assert_eq!(
        command(&["simulator", "open", "iPhone 17", "iPad", "iPhone 17"]).unwrap(),
        ControlCommand::Simulator(SimulatorCommand::Open {
            devices: vec!["iPhone 17".into(), "iPad".into()],
            focus: false,
            placement: Placement::Tab,
        })
    );
    assert_eq!(
        command(&["simulator", "open", "--beside", "--focus", "--json"]).unwrap(),
        ControlCommand::Simulator(SimulatorCommand::Open {
            devices: Vec::new(),
            focus: true,
            placement: Placement::Beside,
        })
    );
    assert!(command(&["simulator", "open", "a", "b", "c", "d", "e"]).is_err());
}

#[test]
fn stopping_everything_has_to_be_said() {
    assert_eq!(
        command(&["simulator", "stop", "--all"]).unwrap(),
        ControlCommand::Simulator(SimulatorCommand::Stop {
            devices: Vec::new()
        })
    );
    assert!(command(&["simulator", "stop"]).is_err());
    assert!(command(&["simulator", "stop", "iPad", "--all"]).is_err());
    assert!(command(&["simulator", "erase"]).is_err());
    assert_eq!(
        command(&["simulator"]).unwrap(),
        ControlCommand::Simulator(SimulatorCommand::List)
    );
}
