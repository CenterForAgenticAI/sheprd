use super::*;
use crate::cli::control::{ControlCommand, LibraryCommand};
use sheprd_library::{Author, Filter, Kind};

fn library(args: &[&str]) -> Result<LibraryCommand, CliError> {
    let mut all = vec!["library"];
    all.extend(args);
    match LaunchOptions::parse(all)?.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            ControlCommand::Library(command) => Ok(command),
            other => panic!("{other:?}"),
        },
        mode => panic!("{mode:?}"),
    }
}

#[test]
fn library_lists_searches_and_finds_files() {
    let list = |filter, limit| {
        Ok(LibraryCommand::List {
            filter: Box::new(filter),
            limit,
        })
    };
    assert_eq!(library(&[]), list(Filter::default(), 20));
    assert_eq!(
        library(&[
            "search", "glass", "pill", "--kind", "media", "--from", "agents"
        ]),
        list(
            Filter {
                kind: Some(Kind::Media),
                author: Some(Author::Agent),
                query: "glass pill".into(),
                ..Filter::default()
            },
            20
        )
    );
    let id = uuid::Uuid::nil();
    assert_eq!(
        library(&["path", &id.to_string()]),
        Ok(LibraryCommand::Path { id })
    );
    for wrong in [
        &["search"][..],
        &["list", "--kind", "secret"],
        &["list", "--from", "nobody"],
        &["path", "../../etc/passwd"],
        &[
            "path",
            "00000000-0000-0000-0000-000000000000",
            "--limit",
            "3",
        ],
        &["purge"],
    ] {
        assert!(library(wrong).is_err(), "{wrong:?}");
    }
}
