use super::*;

fn space(args: &[&str]) -> Result<control::SpaceCommand, ()> {
    let words = std::iter::once("space").chain(args.iter().copied());
    match LaunchOptions::parse(words).map_err(|_| ())?.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            control::ControlCommand::Space(command) => Ok(command),
            other => panic!("not a space command: {other:?}"),
        },
        _ => panic!("control command"),
    }
}

#[test]
fn close_takes_ids_and_flags_in_any_order() {
    assert_eq!(
        space(&[
            "close",
            "--dry-run",
            "space-1",
            "space-2",
            "--force",
            "space-1"
        ]),
        Ok(control::SpaceCommand::Close {
            ids: vec!["space-1".into(), "space-2".into()],
            force: true,
            dry_run: true,
        })
    );
    assert_eq!(
        space(&["close", "space-1"]),
        Ok(control::SpaceCommand::Close {
            ids: vec!["space-1".into()],
            force: false,
            dry_run: false,
        })
    );
}

#[test]
fn close_needs_an_id_and_at_most_128() {
    assert_eq!(space(&["close"]), Err(()));
    assert_eq!(space(&["close", "--force"]), Err(()));
    let many: Vec<String> = (0..129).map(|n| format!("space-{n}")).collect();
    let mut args = vec!["close"];
    args.extend(many.iter().map(String::as_str));
    assert_eq!(space(&args), Err(()));
}

#[test]
fn close_refuses_unknown_flags() {
    assert_eq!(space(&["close", "space-1", "--all"]), Err(()));
}

#[test]
fn list_takes_no_arguments() {
    assert_eq!(space(&["list"]), Ok(control::SpaceCommand::List));
    assert!(space(&["list", "space-1"]).is_err());
}
