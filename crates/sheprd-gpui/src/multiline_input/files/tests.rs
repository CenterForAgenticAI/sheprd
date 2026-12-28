#![allow(clippy::unwrap_used)]

use super::*;

fn at(text: &str, cursor: usize) -> Editing {
    Editing {
        text: text.into(),
        anchor: cursor,
        cursor,
        marked: None,
    }
}

fn renamed(old: &str, new: Option<&str>) -> Renamed {
    (old.into(), new.map(Into::into))
}

#[test]
fn markers_keep_a_space_from_the_words_they_land_between() {
    let one = ["[a.png]".to_owned()];
    assert_eq!(spaced("", 0, &one), "[a.png]");
    assert_eq!(spaced("sunrise by day", 7, &one), " [a.png]");
    assert_eq!(spaced("sunrise by day", 8, &one), "[a.png] ");
    assert_eq!(spaced("sunrise", 3, &one), " [a.png] ");
    assert_eq!(spaced("one\ntwo", 4, &one), "[a.png] ");
    let two = ["[a.png]".to_owned(), "[b.png]".to_owned()];
    assert_eq!(spaced("see", 3, &two), " [a.png] [b.png]");
    assert_eq!(spaced("see", 1, &[]), "");
}

#[test]
fn a_marker_goes_with_its_file_and_the_next_takes_its_number() {
    let text = "Use [a.png] by day, [a.png 2] at night.";
    let edit = rewrite(
        &at(text, text.len()),
        &[
            renamed("[a.png]", None),
            renamed("[a.png 2]", Some("[a.png]")),
        ],
    )
    .unwrap();
    assert_eq!(edit.text, "Use by day, [a.png] at night.");
    assert_eq!(edit.cursor, edit.text.len());
}

#[test]
fn markers_trade_names_at_once() {
    let edit = rewrite(
        &at("[a.png] [a.png 2]", 0),
        &[
            renamed("[a.png]", Some("[a.png 2]")),
            renamed("[a.png 2]", Some("[a.png]")),
        ],
    )
    .unwrap();
    assert_eq!(edit.text, "[a.png 2] [a.png]");
    assert_eq!(edit.cursor, 0);
}

#[test]
fn the_caret_stays_on_its_word() {
    let text = "é [a.png] day";
    // Before the marker, inside it, and in the word after it.
    for (cursor, kept) in [(2, 2), (6, 3), (text.len() - 1, "é day".len() - 1)] {
        let edit = rewrite(&at(text, cursor), &[renamed("[a.png]", None)]).unwrap();
        assert_eq!(edit.text, "é day");
        assert_eq!(edit.cursor, kept, "from {cursor}");
    }
}

#[test]
fn other_brackets_stay_as_they_are() {
    let names = [
        renamed("[a.png]", None),
        renamed("[b.png]", Some("[b.png]")),
    ];
    assert!(rewrite(&at("- [ ] see [b.png] [[a.pn]", 0), &names).is_none());
}
