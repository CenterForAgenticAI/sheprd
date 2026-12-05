#![allow(clippy::unwrap_used)]

use super::{LINE_CHARS, LongText, PREVIEW_CHARS, SHOWN_LINES, UserTextFile};

const RULE: LongText = LongText {
    chars: 2048,
    lines: 4,
};

fn excerpt(file: &UserTextFile) -> Vec<&str> {
    file.excerpt.iter().map(|line| line.as_ref()).collect()
}

#[test]
fn the_excerpt_starts_after_the_preview_line() {
    let file = UserTextFile::from_prompt("Title\n\n\tfirst\n\nsecond\nthird\n", 0, RULE).unwrap();
    assert_eq!(file.preview, "Title");
    assert_eq!(excerpt(&file), ["    first", "", "second", "third"]);
    assert_eq!(file.folded, "    first\nsecond");
    assert_eq!((file.hidden, file.lines), (0, 6));
}

#[test]
fn a_first_line_the_preview_cut_opens_the_excerpt() {
    let first = "a".repeat(PREVIEW_CHARS + 1);
    let prompt = format!("{first}\nnext\nmore\nlast");
    let file = UserTextFile::from_prompt(&prompt, 0, RULE).unwrap();
    assert_eq!(file.preview.chars().count(), PREVIEW_CHARS);
    assert_eq!(excerpt(&file)[0], first);
}

#[test]
fn the_excerpt_is_bounded_and_counts_what_it_leaves_out() {
    let long = "界".repeat(LINE_CHARS + 5);
    let prompt = format!("Title\n{long}\n{}", "line\n".repeat(SHOWN_LINES + 10));
    let file = UserTextFile::from_prompt(&prompt, 0, RULE).unwrap();
    assert_eq!(file.excerpt.len(), SHOWN_LINES);
    assert_eq!(file.hidden, 11);
    assert_eq!(file.excerpt[0].chars().count(), LINE_CHARS + 1);
    assert!(file.excerpt[0].ends_with('…'));
    assert!(!file.excerpt.iter().any(|line| line.contains('\u{202e}')));
}
