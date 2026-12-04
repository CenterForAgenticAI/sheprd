//! `automation approve FILE [--host ID]` parses without touching the file;
//! the client resolves it.
use super::*;
use control::{AutomationCommand, ControlCommand};

fn command(args: &[&str]) -> Result<ControlCommand, CliError> {
    match LaunchOptions::parse(args.iter().copied()) {
        Ok(LaunchOptions {
            mode: LaunchMode::Control(invocation),
            ..
        }) => Ok(invocation.command),
        Ok(other) => panic!("automation parsed as {:?}", other.mode),
        Err(error) => Err(error),
    }
}

#[test]
fn approve_names_a_file_and_maybe_a_host() {
    assert_eq!(
        command(&["automation", "approve", "nightly.luau"]).unwrap(),
        ControlCommand::Automation(AutomationCommand::Approve {
            file: "nightly.luau".into(),
            host: None,
        })
    );
    assert_eq!(
        command(&[
            "automation",
            "approve",
            "--host",
            "buildbox",
            "/srv/.herdr/automations/a.luau",
            "--json",
        ])
        .unwrap(),
        ControlCommand::Automation(AutomationCommand::Approve {
            file: "/srv/.herdr/automations/a.luau".into(),
            host: Some("buildbox".into()),
        })
    );
}

#[test]
fn approve_refuses_a_missing_file_or_an_unknown_verb() {
    assert!(command(&["automation", "approve"]).is_err());
    assert!(command(&["automation"]).is_err());
    assert!(command(&["automation", "pause", "a.luau"]).is_err());
    assert!(command(&["automation", "approve", "a.luau", "b.luau"]).is_err());
}

#[test]
fn run_parses_selection_and_typed_inputs() {
    use sheprd_automation::report::{InputKind, ItemRef, RunInput};

    assert_eq!(
        command(&["automation", "run", "review-spaces", "--selection"]).unwrap(),
        ControlCommand::Automation(AutomationCommand::Run {
            file: "review-spaces".into(),
            trigger: None,
            host: None,
            selection: true,
            input: None,
        })
    );
    assert_eq!(
        command(&[
            "automation",
            "run",
            "/repo/.herdr/automations/review.luau",
            "--trigger",
            "review",
            "--host",
            "buildbox",
            "--space",
            "w1",
            "--space",
            "/repo/wt-2",
        ])
        .unwrap(),
        ControlCommand::Automation(AutomationCommand::Run {
            file: "/repo/.herdr/automations/review.luau".into(),
            trigger: Some("review".into()),
            host: Some("buildbox".into()),
            selection: false,
            input: Some(RunInput::new(
                InputKind::Space,
                vec![
                    ItemRef::Space {
                        id: Some("w1".into()),
                        path: None,
                        name: None,
                    },
                    ItemRef::Space {
                        id: None,
                        path: Some("/repo/wt-2".into()),
                        name: None,
                    },
                ],
            )),
        })
    );
    // Cannot mix --selection with explicit inputs, or mix two kinds.
    assert!(
        command(&[
            "automation",
            "run",
            "a.luau",
            "--selection",
            "--space",
            "w1"
        ])
        .is_err()
    );
    assert!(
        command(&[
            "automation",
            "run",
            "a.luau",
            "--space",
            "w1",
            "--file",
            "/a.rs"
        ])
        .is_err()
    );
}

#[test]
fn approve_has_its_own_help() {
    assert_eq!(
        command(&["automation", "--help"]).unwrap(),
        ControlCommand::Help(Some("automation"))
    );
}
