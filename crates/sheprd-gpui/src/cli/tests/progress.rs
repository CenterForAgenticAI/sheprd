use super::*;
use crate::control::protocol::work::{Progress, ProgressState};
use control::{ControlCommand, ProgressCommand};

fn parsed(args: &[&str]) -> Result<ControlCommand, CliError> {
    let options = LaunchOptions::parse(args.iter().copied())?;
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    Ok(invocation.command)
}

fn set(state: ProgressState, label: Option<&str>) -> ControlCommand {
    ControlCommand::Progress(ProgressCommand::Set(Progress {
        state,
        label: label.map(str::to_owned),
    }))
}

#[test]
fn progress_takes_a_percent_a_state_or_clear() {
    let running = |percent| ProgressState::Running { percent };
    for (args, expected) in [
        (
            &["progress"][..],
            ControlCommand::Progress(ProgressCommand::Status),
        ),
        (
            &["progress", "status"],
            ControlCommand::Progress(ProgressCommand::Status),
        ),
        (
            &["progress", "clear"],
            ControlCommand::Progress(ProgressCommand::Clear),
        ),
        (&["progress", "15"], set(running(15), None)),
        (&["progress", "0%"], set(running(0), None)),
        (
            &["progress", "100%", "--label", "Running tests"],
            set(running(100), Some("Running tests")),
        ),
        (
            &["progress", "--label", "Indexing", "busy"],
            set(ProgressState::Busy, Some("Indexing")),
        ),
        (&["progress", "done"], set(ProgressState::Done, None)),
        (
            &["progress", "failed"],
            set(ProgressState::Failed { percent: None }, None),
        ),
        (
            &["progress", "failed", "42%", "--label", "cargo test failed"],
            set(
                ProgressState::Failed { percent: Some(42) },
                Some("cargo test failed"),
            ),
        ),
    ] {
        assert_eq!(parsed(args).unwrap(), expected, "{args:?}");
    }
}

#[test]
fn progress_refuses_what_it_cannot_show() {
    for args in [
        &["progress", "101"][..],
        &["progress", "-5"],
        &["progress", "15.5"],
        &["progress", "paused"],
        &["progress", "15", "20"],
        &["progress", "failed", "300"],
        &["progress", "clear", "--label", "x"],
        &["progress", "status", "--label", "x"],
        &["progress", "--label", "x"],
        &["progress", "15", "--label"],
    ] {
        assert!(parsed(args).is_err(), "{args:?}");
    }
}
