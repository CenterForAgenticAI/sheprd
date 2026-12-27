use super::*;

#[test]
fn a_mark_goes_on_once_and_comes_off_again() {
    let on = SpaceNaming::Prefix("auto: ".into());
    let off = SpaceNaming::RemovePrefix("auto: ".into());
    assert_eq!(on.apply("fix login"), "auto: fix login");
    assert_eq!(on.apply("auto: fix login"), "auto: fix login");
    assert_eq!(off.apply("auto: fix login"), "fix login");
    assert_eq!(off.apply("fix login"), "fix login");
    assert_eq!(off.apply("auto:"), "", "nothing left to call it");
    assert_eq!(SpaceNaming::Label(" new ".into()).apply("old"), "new");
}

#[test]
fn space_rename_has_a_stable_wire_form() {
    let op = WorkOp::SpaceRename {
        naming: SpaceNaming::RemovePrefix("auto: ".into()),
    };
    let text = serde_json::to_string(&op).unwrap();
    assert_eq!(
        text,
        r#"{"op":"space_rename","naming":{"remove_prefix":"auto: "}}"#
    );
    assert_eq!(serde_json::from_str::<WorkOp>(&text).unwrap(), op);

    let reply = Reply::SpaceRenamed {
        space: SpaceRenameInfo {
            workspace: "space-1".into(),
            label: "auto: fix".into(),
            previous: "fix".into(),
        },
    };
    assert_eq!(
        serde_json::to_string(&reply).unwrap(),
        r#"{"kind":"space_renamed","space":{"workspace":"space-1","label":"auto: fix","previous":"fix"}}"#
    );
}
