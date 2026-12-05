use super::*;
use control::{ControlCommand, DemoCommand};

fn demo(args: &[&str]) -> Result<ControlCommand, CliError> {
    let mut all = vec!["demo"];
    all.extend_from_slice(args);
    match LaunchOptions::parse(all)?.mode {
        LaunchMode::Control(invocation) => Ok(invocation.command),
        mode => panic!("{mode:?}"),
    }
}

#[test]
fn demo_shows_status_by_default_and_takes_each_verb() {
    let command = |command| ControlCommand::Demo(command);
    assert_eq!(demo(&[]).unwrap(), command(DemoCommand::Status));
    assert_eq!(
        demo(&["start"]).unwrap(),
        command(DemoCommand::Start {
            preset: sheprd_demo::Preset::Team
        })
    );
    assert_eq!(
        demo(&["start", "--preset", "starter"]).unwrap(),
        command(DemoCommand::Start {
            preset: sheprd_demo::Preset::Starter
        })
    );
    assert_eq!(demo(&["stop"]).unwrap(), command(DemoCommand::Stop));
    assert_eq!(
        demo(&["reset"]).unwrap(),
        command(DemoCommand::Reset { preset: None })
    );
    assert_eq!(
        demo(&["reset", "--preset", "warrior"]).unwrap(),
        command(DemoCommand::Reset {
            preset: Some(sheprd_demo::Preset::Warrior)
        })
    );
    assert_eq!(
        demo(&["journal"]).unwrap(),
        command(DemoCommand::Journal { lines: 50 })
    );
    assert_eq!(
        demo(&["journal", "--lines", "5"]).unwrap(),
        command(DemoCommand::Journal { lines: 5 })
    );
}

#[test]
fn demo_refuses_unknown_verbs_and_misplaced_options() {
    assert!(demo(&["launch"]).is_err());
    assert!(demo(&["journal", "--lines", "0"]).is_err());
    assert!(demo(&["start", "--lines", "5"]).is_err());
    assert!(demo(&["start", "--preset", "huge"]).is_err());
    assert!(demo(&["stop", "--preset", "team"]).is_err());
}
