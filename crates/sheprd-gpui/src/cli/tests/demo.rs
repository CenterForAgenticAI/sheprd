use super::*;
use control::{ControlCommand, DemoCommand, DemoResetOverrides};
use std::path::PathBuf;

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
            options: sheprd_demo::LaunchOptions::default(),
            phone: None,
            profile: None,
        })
    );
    assert_eq!(
        demo(&["start", "--preset", "starter"]).unwrap(),
        command(DemoCommand::Start {
            options: sheprd_demo::LaunchOptions {
                preset: sheprd_demo::Preset::Starter,
                ..Default::default()
            },
            phone: None,
            profile: None,
        })
    );
    assert_eq!(
        demo(&[
            "start",
            "--preset",
            "stress",
            "--scenario",
            "pr-failing-checks",
            "--seed",
            "99",
            "--hosts",
            "4",
            "--agents",
            "20",
            "--tps",
            "120",
            "--clock",
            "manual",
            "--bare",
            "--profile",
            "/tmp/custom-demo",
        ])
        .unwrap(),
        command(DemoCommand::Start {
            options: sheprd_demo::LaunchOptions {
                preset: sheprd_demo::Preset::Stress,
                scenario: Some("pr-failing-checks".to_owned()),
                seed: 99,
                seed_explicit: true,
                hosts: Some(4),
                agents: Some(20),
                tps: Some(120),
                clock: sheprd_demo::ClockMode::Manual,
                bare: true,
            },
            phone: None,
            profile: Some(PathBuf::from("/tmp/custom-demo")),
        })
    );
    assert_eq!(demo(&["stop"]).unwrap(), command(DemoCommand::Stop));
    assert_eq!(
        demo(&["reset"]).unwrap(),
        command(DemoCommand::Reset {
            overrides: DemoResetOverrides::default(),
            phone: None,
            profile: None,
        })
    );
    assert_eq!(
        demo(&["reset", "--preset", "warrior"]).unwrap(),
        command(DemoCommand::Reset {
            overrides: DemoResetOverrides {
                preset: Some(sheprd_demo::Preset::Warrior),
                ..Default::default()
            },
            phone: None,
            profile: None,
        })
    );
    let ControlCommand::Demo(DemoCommand::Reset { overrides, .. }) =
        demo(&["reset", "--bare"]).unwrap()
    else {
        panic!("expected reset");
    };
    let mut saved = sheprd_demo::LaunchOptions {
        preset: sheprd_demo::Preset::Stress,
        scenario: Some("tour".to_owned()),
        seed: 77,
        seed_explicit: true,
        hosts: Some(4),
        agents: Some(16),
        tps: Some(60),
        clock: sheprd_demo::ClockMode::Manual,
        bare: false,
    };
    overrides.apply(&mut saved);
    assert!(saved.bare);
    assert_eq!(saved.preset, sheprd_demo::Preset::Stress);
    assert_eq!(saved.clock, sheprd_demo::ClockMode::Manual);
    assert_eq!(saved.seed, 77);
    assert_eq!(saved.tps, Some(60));
    assert_eq!(saved.scenario.as_deref(), Some("tour"));
    assert_eq!(
        demo(&["journal"]).unwrap(),
        command(DemoCommand::Journal {
            lines: 50,
            follow: false,
            kind: None,
        })
    );
    assert_eq!(
        demo(&["journal", "--lines", "5", "--follow", "--kind", "pr_action"]).unwrap(),
        command(DemoCommand::Journal {
            lines: 5,
            follow: true,
            kind: Some(sheprd_demo::Effect::PrAction),
        })
    );
    assert_eq!(
        demo(&["tick"]).unwrap(),
        command(DemoCommand::Tick { steps: 1 })
    );
    assert_eq!(
        demo(&["tick", "12"]).unwrap(),
        command(DemoCommand::Tick { steps: 12 })
    );
    assert_eq!(
        demo(&["set", "t1", "blocked"]).unwrap(),
        command(DemoCommand::Set {
            agent: "t1".to_owned(),
            state: sheprd_demo::AgentState::Blocked,
        })
    );
    assert_eq!(demo(&["stats"]).unwrap(), command(DemoCommand::Stats));
}

#[test]
fn demo_refuses_unknown_verbs_and_misplaced_options() {
    assert!(demo(&["launch"]).is_err());
    assert!(demo(&["journal", "--lines", "0"]).is_err());
    assert!(demo(&["journal", "--kind", "bogus"]).is_err());
    assert!(demo(&["start", "--lines", "5"]).is_err());
    assert!(demo(&["start", "--follow"]).is_err());
    assert!(demo(&["start", "--preset", "huge"]).is_err());
    assert!(demo(&["start", "--clock", "fast"]).is_err());
    assert!(demo(&["stop", "--preset", "team"]).is_err());
    assert!(demo(&["tick", "0"]).is_err());
    assert!(demo(&["set", "t1", "bogus"]).is_err());
}

#[test]
fn demo_start_takes_a_phone_and_pair_takes_a_target() {
    use crate::demo::phone::{Reach, Target};
    let command = |command| ControlCommand::Demo(command);
    assert_eq!(
        demo(&["start", "--phone"]).unwrap(),
        command(DemoCommand::Start {
            options: sheprd_demo::LaunchOptions::default(),
            phone: Some(Reach::ThisComputer),
            profile: None,
        })
    );
    assert_eq!(
        demo(&["start", "--phone", "--lan"]).unwrap(),
        command(DemoCommand::Start {
            options: sheprd_demo::LaunchOptions::default(),
            phone: Some(Reach::Network),
            profile: None,
        })
    );
    assert_eq!(
        demo(&["pair"]).unwrap(),
        command(DemoCommand::Pair {
            target: Target::Simulator
        })
    );
    assert_eq!(
        demo(&["pair", "--emulator"]).unwrap(),
        command(DemoCommand::Pair {
            target: Target::Emulator
        })
    );
    assert!(demo(&["pair", "--emulator", "--device"]).is_err());
    assert!(demo(&["pair", "--phone"]).is_err());
    assert!(demo(&["start", "--device"]).is_err());
}
