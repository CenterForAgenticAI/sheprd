use super::*;
use core::prelude::v1::test;
use sheprd_chat_protocol::{Entry, OutlineTurn};

fn prompt(text: &str, files: usize) -> Entry {
    Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files,
            note: None,
        },
    }
}

#[test]
fn a_prompt_is_its_typed_words_or_else_its_files() {
    let entry = prompt("look\nhere\n\u{1f4ce} a.png", 1);
    assert_eq!(asked(&FirstPrompt::Entry(&entry)), "look\nhere");
    let entry = prompt("\u{1f4ce} a.png", 1);
    assert_eq!(asked(&FirstPrompt::Entry(&entry)), "\u{1f4ce} a.png");
}

#[test]
fn a_name_the_outline_cut_says_so() {
    let mut turn = OutlineTurn {
        id: EntryId(1),
        label: "Fix it".into(),
        summary: String::new(),
        personal: Some(true),
    };
    assert_eq!(asked(&FirstPrompt::Named(&turn)), "Fix it");
    turn.label = "a".repeat(OUTLINE_LABEL);
    assert!(asked(&FirstPrompt::Named(&turn)).ends_with("a…"));
}

#[test]
fn the_line_runs_on_and_the_card_keeps_lines_both_bounded() {
    assert_eq!(line("one\n\n two"), "one two");
    assert_eq!(whole("one\n\ntwo\u{7}"), "one\n\ntwo");
    let long = "\u{1f4ce}".repeat(100_000);
    assert!(line(&long).len() <= MAX_LINE);
    assert!(whole(&long).len() <= MAX_WHOLE + '…'.len_utf8());
    assert!(whole(&long).ends_with('…'));
}
