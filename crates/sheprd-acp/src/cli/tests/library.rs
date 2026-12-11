use super::*;
use crate::library::Command;

#[test]
fn library_commands_and_their_options() {
    let id = uuid::Uuid::nil();
    let text = id.to_string();
    let library = |command| Ok(Parsed::Library(command));
    assert_eq!(
        parse(args(&["library", "export"])),
        library(Command::Export {
            after: 0,
            replica: None
        })
    );
    assert_eq!(
        parse(args(&[
            "library",
            "export",
            "--after",
            "7",
            "--replica",
            &text
        ])),
        library(Command::Export {
            after: 7,
            replica: Some(id)
        })
    );
    assert_eq!(
        parse(args(&["library", "fetch", &text])),
        library(Command::Fetch(id))
    );
    assert_eq!(
        parse(args(&["library", "purge", "--before", "9", "--dry-run"])),
        library(Command::Purge {
            before: 9,
            dry_run: true
        })
    );
    for wrong in [
        &["library", "purge"][..],
        &["library", "fetch"],
        &["library", "fetch", "../copies"],
        &["library", "export", "--before", "1"],
        &["library", "wipe"],
    ] {
        assert!(parse(args(wrong)).is_err(), "{wrong:?}");
    }
}
