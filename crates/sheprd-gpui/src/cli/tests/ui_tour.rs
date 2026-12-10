use super::*;
use crate::tour::Chapter;
use control::{ControlCommand, Invocation, UiCommand};

fn parse(args: &[&str]) -> Result<Invocation, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => invocation,
        mode => panic!("{args:?} parsed as {mode:?}"),
    })
}

#[test]
fn ui_tour_opens_at_the_start_or_at_any_chapter_by_name() {
    assert_eq!(
        parse(&["ui", "tour"]).unwrap().command,
        ControlCommand::Ui(UiCommand::Tour(None))
    );
    for &chapter in Chapter::ALL {
        assert_eq!(
            parse(&["ui", "tour", chapter.name(), "--json"]).unwrap(),
            Invocation {
                command: ControlCommand::Ui(UiCommand::Tour(Some(chapter))),
                json: true,
                window: None,
            }
        );
    }
}

#[test]
fn ui_tour_refuses_an_unknown_chapter_and_names_them_all() {
    let names: Vec<&str> = Chapter::ALL.iter().map(|chapter| chapter.name()).collect();
    let refused = parse(&["ui", "tour", "settings"]).unwrap_err();
    assert!(
        matches!(refused, CliError::InvalidValue(listed) if listed == names.join("|")),
        "{refused:?}"
    );
}
