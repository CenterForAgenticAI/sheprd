use super::*;
use sheprd_chat_protocol::{Entry, component};

fn show(harness: &mut Harness, id: &str, source: &str) {
    harness.command(
        1,
        Command::ShowComponent {
            id: id.to_owned(),
            source: source.to_owned(),
        },
    );
}

fn said(harness: &Harness) -> Vec<String> {
    let text = |entry: &Entry| match &entry.kind {
        EntryKind::Agent { text } => Some(text.clone()),
        _ => None,
    };
    let entries = &harness.session.transcript().entries;
    entries.iter().filter_map(text).collect()
}

#[test]
fn a_component_is_updated_in_place_until_the_next_prompt() {
    let mut harness = ready();
    let turn = prompt(&mut harness, 1, "compare them");
    show(&mut harness, "table", "one");
    show(&mut harness, "other", "two");
    show(&mut harness, "table", "three");
    assert_eq!(
        said(&harness),
        [component::message("three"), component::message("two")]
    );
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    prompt(&mut harness, 1, "again");
    show(&mut harness, "table", "four");
    assert_eq!(
        said(&harness),
        ["three", "two", "four"].map(component::message)
    );
}

#[test]
fn a_component_after_linked_pictures_is_updated_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    std::fs::write(dir.path().join("chart.png"), png).unwrap();
    let mut harness = ready();
    harness.session.config.cwd = dir.path().to_owned();
    prompt(&mut harness, 1, "draw it");
    let text = "Here it is: ![Sales](chart.png)";
    harness.agent_says(text);
    show(&mut harness, "table", "one");
    show(&mut harness, "table", "two");
    assert_eq!(said(&harness), [text.to_owned(), component::message("two")]);
    let images = |entry: &&Entry| matches!(entry.kind, EntryKind::Image { .. });
    let entries = &harness.session.transcript().entries;
    assert_eq!(entries.iter().filter(images).count(), 1);
}

#[test]
fn an_empty_or_oversized_component_is_refused() {
    let mut harness = ready();
    show(&mut harness, "a", " ");
    show(&mut harness, "bad id", "x");
    show(&mut harness, "a", &"x".repeat(component::MAX_SOURCE + 1));
    assert!(said(&harness).is_empty());
}
