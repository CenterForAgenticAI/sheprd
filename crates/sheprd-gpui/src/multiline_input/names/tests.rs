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

/// The files at these places of a batch, by these markers.
fn names(files: &[(usize, &str)]) -> Names {
    files
        .iter()
        .map(|&(index, marker)| (FileKey::Copying(0, index), marker.to_owned()))
        .collect()
}

#[test]
fn a_marker_goes_with_its_file_and_the_next_takes_its_number() {
    let text = "Use [a.png] by day, [a.png 2] at night.";
    let edit = rewrite(
        &at(text, text.len()),
        &names(&[(0, "[a.png]"), (1, "[a.png 2]")]),
        &names(&[(1, "[a.png]")]),
    )
    .unwrap();
    assert_eq!(edit.text, "Use by day, [a.png] at night.");
    assert_eq!(edit.cursor, edit.text.len());
}

#[test]
fn markers_trade_names_at_once() {
    let edit = rewrite(
        &at("[a.png] [a.png 2]", 0),
        &names(&[(0, "[a.png]"), (1, "[a.png 2]")]),
        &names(&[(1, "[a.png]"), (0, "[a.png 2]")]),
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
        let edit = rewrite(&at(text, cursor), &names(&[(0, "[a.png]")]), &names(&[])).unwrap();
        assert_eq!(edit.text, "é day");
        assert_eq!(edit.cursor, kept, "from {cursor}");
    }
}

#[test]
fn other_brackets_stay_as_they_are() {
    let from = names(&[(0, "[a.png]"), (1, "[b.png]")]);
    let to = names(&[(1, "[b.png]")]);
    assert!(rewrite(&at("- [ ] see [b.png] [[a.pn]", 0), &from, &to).is_none());
}

#[test]
fn copied_files_go_by_their_paths() {
    let mut all = names(&[(0, "[a.png]"), (1, "[b.png]")]);
    arrived(&mut all, 1, &["/other".into()]);
    assert_eq!(all, names(&[(0, "[a.png]"), (1, "[b.png]")]));
    arrived(&mut all, 0, &["/host/a.png".into(), "/host/b.png".into()]);
    let keys: Vec<_> = all.iter().map(|(file, _)| file.clone()).collect();
    assert_eq!(
        keys,
        ["/host/a.png", "/host/b.png"].map(|path| FileKey::Attached(path.into()))
    );
}
