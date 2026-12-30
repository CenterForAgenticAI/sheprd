use super::*;
use crate::control::protocol::hosts::{CapacityRange, MetricsRange};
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

#[test]
fn metrics_takes_an_optional_range() {
    assert_eq!(
        parse(&["metrics"]).unwrap(),
        ControlCommand::Metrics { range: None }
    );
    assert_eq!(
        parse(&["metrics", "--range", "6h", "--json"]).unwrap(),
        ControlCommand::Metrics {
            range: Some(MetricsRange::SixHours)
        }
    );
    assert!(matches!(
        parse(&["metrics", "--range", "2h"]),
        Err(CliError::InvalidValue("1h|6h|24h|7d|30d|90d"))
    ));
}
