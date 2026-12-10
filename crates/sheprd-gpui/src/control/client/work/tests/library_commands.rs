use super::*;
use crate::cli::control::LibraryCommand;
use sheprd_library::{Author, Content, Filter, Host, Kind, Library, New, Source};

fn list(query: &str) -> LibraryCommand {
    LibraryCommand::List {
        filter: Box::new(Filter {
            query: query.into(),
            ..Filter::default()
        }),
        limit: 20,
    }
}

#[test]
fn a_missing_library_lists_nothing_and_is_not_created() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library/library.sqlite3");
    let listed = library::run_at(&path, list("")).unwrap();
    assert_eq!(listed.json["items"], serde_json::json!([]));
    assert!(!path.exists());
}

#[test]
fn items_list_with_their_chat_and_give_their_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library/library.sqlite3");
    let host = Host {
        id: "h".into(),
        label: "studio".into(),
    };
    let new = New {
        kind: Kind::Mockup,
        author: Author::Agent,
        at: 1_000,
        title: Some("Settings\u{1b}[31m ideas".into()),
        detail: None,
        url: None,
        name: None,
        mime: Some("text/html".into()),
        content: Content::Bytes(b"<p>".to_vec()),
        source: Source {
            chat: "Settings button".into(),
            ..Source::default()
        },
    };
    let id = Library::open(&path).unwrap().record(&host, new).unwrap();
    let listed = library::run_at(&path, list("button ideas")).unwrap();
    assert!(listed.text.contains(&id.to_string()));
    assert!(listed.text.contains("(Settings button · studio)"));
    // What a chat named cannot drive the terminal it is listed in.
    assert!(!listed.text.contains('\u{1b}'));
    let found = library::run_at(&path, LibraryCommand::Path { id }).unwrap();
    assert_eq!(std::fs::read(found.text.trim()).unwrap(), b"<p>");
}
