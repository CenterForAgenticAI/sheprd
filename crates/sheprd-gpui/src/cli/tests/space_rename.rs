use super::*;
use crate::control::protocol::work::SpaceNaming;

fn rename(args: &[&str]) -> Result<SpaceNaming, ()> {
    let words = ["space", "rename"].iter().chain(args).copied();
    match LaunchOptions::parse(words).map_err(|_| ())?.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            control::ControlCommand::Space(control::SpaceCommand::Rename(naming)) => Ok(naming),
            other => panic!("not a rename: {other:?}"),
        },
        _ => panic!("control command"),
    }
}

#[test]
fn rename_takes_a_label_or_one_mark_kept_as_typed() {
    assert_eq!(
        rename(&["Fix login"]),
        Ok(SpaceNaming::Label("Fix login".into()))
    );
    assert_eq!(
        rename(&["--prefix", "auto: "]),
        Ok(SpaceNaming::Prefix("auto: ".into()))
    );
    assert_eq!(
        rename(&["--remove-prefix", "auto: "]),
        Ok(SpaceNaming::RemovePrefix("auto: ".into()))
    );
}

#[test]
fn rename_refuses_none_several_or_unusable_names() {
    let long = "x".repeat(257);
    for args in [
        &[][..],
        &["a", "b"],
        &["a", "--prefix", "b"],
        &["--prefix", "a", "--remove-prefix", "b"],
        &["  "],
        &["a\nb"],
        &[long.as_str()],
    ] {
        assert_eq!(rename(args), Err(()), "{args:?}");
    }
}
