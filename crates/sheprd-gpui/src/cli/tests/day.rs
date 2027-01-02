use super::*;
use control::{ControlCommand, Date, DayCommand};

fn parse(args: &[&str]) -> Result<DayCommand, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            ControlCommand::Day(command) => command,
            command => panic!("{args:?} parsed as {command:?}"),
        },
        mode => panic!("{args:?} parsed as {mode:?}"),
    })
}

#[test]
fn day_reads_today_unless_told_which() {
    let show = |date| DayCommand::Show {
        date,
        kinds: Vec::new(),
        limit: None,
    };
    assert_eq!(parse(&["day"]).unwrap(), show(Date::Today));
    assert_eq!(parse(&["day", "today"]).unwrap(), show(Date::Today));
    assert_eq!(parse(&["day", "yesterday"]).unwrap(), show(Date::Yesterday));
    assert_eq!(
        parse(&["day", "2026-12-30", "--json"]).unwrap(),
        show(Date::On("2026-12-30".parse().unwrap()))
    );
    assert_eq!(parse(&["day", "list"]).unwrap(), DayCommand::List);
}

#[test]
fn day_takes_kinds_and_a_limit() {
    assert_eq!(
        parse(&["day", "--kind", "place", "--kind", "chat", "--limit", "5"]).unwrap(),
        DayCommand::Show {
            date: Date::Today,
            kinds: vec!["place", "chat"],
            limit: Some(5),
        }
    );
    for wrong in [
        &["day", "--kind", "keystrokes"][..],
        &["day", "--limit", "0"],
        &["day", "30/12/2026"],
        &["day", "list", "--kind", "place"],
    ] {
        assert!(parse(wrong).is_err(), "{wrong:?}");
    }
}
