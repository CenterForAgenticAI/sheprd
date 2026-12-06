use super::*;
use crate::control::protocol::hosts::CapacityRange;
use control::ControlCommand;

fn parse(args: &[&str]) -> Result<ControlCommand, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => invocation.command,
        mode => panic!("{args:?} parsed as {mode:?}"),
    })
}

#[test]
fn capacity_takes_an_optional_range() {
    assert_eq!(
        parse(&["capacity"]).unwrap(),
        ControlCommand::Capacity { range: None }
    );
    assert_eq!(
        parse(&["capacity", "--range", "90d", "--json"]).unwrap(),
        ControlCommand::Capacity {
            range: Some(CapacityRange::Quarter)
        }
    );
    assert!(matches!(
        parse(&["capacity", "--range", "1y"]),
        Err(CliError::InvalidValue("24h|7d|30d|90d"))
    ));
}
