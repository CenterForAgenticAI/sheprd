use super::*;
use core::prelude::v1::test;
use sheprd_chat_protocol::TurnSummary;

const PASSED: &str = "A check passed.";
const FAILED: &str = "A check failed.";

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files: 0,
            note: None,
            guest: None,
        },
    }
}

/// A turn of three entries from `id`, ended at `id` seconds.
fn turn(id: u64, prompt: &str, reply: &str) -> Vec<Entry> {
    vec![
        user(id, prompt),
        Entry {
            id: EntryId(id + 1),
            kind: EntryKind::Agent { text: reply.into() },
        },
        Entry {
            id: EntryId(id + 2),
            kind: EntryKind::Turn(TurnSummary {
                model: None,
                duration_ms: 1_000,
                ended_ms: Some(id * 1_000),
                end: TurnEnd::Done,
                patch: None,
                tokens: None,
            }),
        },
    ]
}

fn news(pull: u64, item: &str) -> String {
    news_of("acme/app", pull, item)
}

fn news_of(repo: &str, pull: u64, item: &str) -> String {
    format!(
        "{}\n\n{repo}#{pull} (https://github.com/{repo}/pull/{pull}):\n- {item}\n\nLook closer with `gh pr checks`.",
        Automatic::PullRequests.header()
    )
}

fn sync(updates: &mut Updates, entries: &[Entry], open: &mut HashSet<EntryId>) -> Vec<EntryId> {
    let keys: Vec<_> = entries.iter().map(|entry| (entry.id, 1)).collect();
    updates.sync(entries, &keys, open, None, &Seen::default())
}

fn read(entries: &[Entry]) -> Updates {
    let mut updates = Updates::default();
    sync(&mut updates, entries, &mut HashSet::new());
    updates
}

#[test]
fn passing_checks_fold_into_the_last_and_a_failure_stands_alone() {
    let entries = [
        turn(10, "Fix it", "Done."),
        turn(20, &news(7, PASSED), "One passed."),
        turn(30, &news(7, PASSED), "**Two** passed.\n::next Merge it"),
        turn(40, &news(7, FAILED), "Lint failed."),
    ]
    .concat();
    let updates = read(&entries);
    assert!(updates.line(EntryId(10)).is_none());
    assert!(
        !updates.hides(EntryId(12)),
        "the person's turn keeps its end"
    );
    for id in 20..=22 {
        assert_eq!(updates.folded(EntryId(id)), Some(EntryId(30)));
    }
    let run = updates.line(EntryId(30)).unwrap();
    assert_eq!(run.digest.text, "#7 \u{b7} 2 checks passed");
    assert_eq!((run.from_ms, run.to_ms), (Some(19_000), Some(29_000)));
    let said: Vec<_> = run.replies.iter().map(|reply| &*reply.text).collect();
    assert_eq!(said, ["One passed.", "Two passed."]);
    assert!(updates.quiet(EntryId(32)));
    let failed = updates.line(EntryId(40)).unwrap();
    assert_eq!(failed.digest.mark, Mark::Failed);
    assert!(failed.replies.is_empty());
}

#[test]
fn a_run_breaks_at_another_pull_request_and_at_the_person() {
    let entries = [
        turn(10, &news(7, PASSED), "One."),
        turn(20, &news(8, PASSED), "Other."),
        turn(30, "And now?", "Waiting."),
        turn(40, &news(8, PASSED), "Two."),
    ]
    .concat();
    let updates = read(&entries);
    for id in [10, 20, 40] {
        assert!(updates.line(EntryId(id)).unwrap().replies.is_empty());
    }
}

#[test]
fn a_turn_that_did_something_never_folds_and_keeps_its_end() {
    let mut worked = turn(10, &news(7, PASSED), "Pushed.");
    if let EntryKind::Turn(summary) = &mut worked[2].kind {
        summary.end = TurnEnd::Failed;
    }
    let shown = turn(20, &news(7, PASSED), "::button[Merge](https://x.y)");
    let updates = read(&[worked, shown, turn(30, &news(7, PASSED), "Ok.")].concat());
    for id in 10..=22 {
        assert!(!updates.hides(EntryId(id)), "{id}");
    }
}

#[test]
fn a_reply_that_draws_more_than_words_never_folds() {
    for reply in [
        "Pick one:\n```html\n<b>A</b>\n```",
        "Pick one:\n~~~sheprd-luau\nreturn 1\n~~~",
        "Look: ![the page](/tmp/a.png)",
        "Watch:\n\n[the page](/tmp/a.mp4)",
    ] {
        let entries = [
            turn(10, &news(7, PASSED), reply),
            turn(20, &news(7, PASSED), "Ok."),
        ]
        .concat();
        let updates = read(&entries);
        assert!(updates.line(EntryId(10)).is_some(), "{reply}");
        assert!(!updates.hides(EntryId(11)), "{reply}");
    }
}

#[test]
fn user_commands_file_changes_and_pictures_never_fold() {
    let picture = r#"[{"type":"image","image":{"data":"","mime_type":"image/png"}}]"#;
    for (id, kind, content, folds) in [
        ("local", "user_command", "[]", false),
        ("sheprd-run-1", "execute", "[]", true),
        ("t", "execute", "[]", true),
        ("t", "read", "[]", true),
        ("t", "read", picture, false),
        ("t", "edit", "[]", false),
        ("t", "delete", "[]", false),
        ("t", "move", "[]", false),
    ] {
        let tool =
            format!(r#"{{"call_id":"{id}","title":"T","kind":"{kind}","content":{content}}}"#);
        let mut entries = turn(10, &news(7, PASSED), "Ok.");
        entries.insert(
            2,
            Entry {
                id: EntryId(13),
                kind: EntryKind::Tool(serde_json::from_str(&tool).unwrap()),
            },
        );
        entries.extend(turn(20, &news(7, PASSED), "Ok."));
        assert_eq!(read(&entries).hides(EntryId(13)), folds, "{tool}");
    }
}

#[test]
fn pull_requests_of_two_repositories_with_one_number_stay_apart() {
    let entries = [
        turn(10, &news_of("acme/app", 7, PASSED), "One."),
        turn(20, &news_of("other/lib", 7, PASSED), "Two."),
    ]
    .concat();
    let updates = read(&entries);
    for id in [10, 20] {
        let line = updates.line(EntryId(id)).unwrap();
        assert_eq!(line.digest.text, "#7 \u{b7} A check passed");
    }
}

#[test]
fn an_update_steered_into_a_persons_turn_has_a_line_but_no_fold() {
    let mut entries = turn(10, "Fix it", "On it.");
    entries.pop();
    entries.extend(turn(20, &news(7, PASSED), "Done."));
    entries.extend(turn(30, &news(7, PASSED), "Ok."));
    let updates = read(&entries);
    assert!(updates.line(EntryId(20)).is_some());
    assert!(!updates.hides(EntryId(20)));
    assert!(!updates.hides(EntryId(22)), "the person's turn ends here");
}

#[test]
fn a_guests_words_are_never_an_update() {
    let mut entries = turn(10, &news(7, PASSED), "Ok.");
    if let EntryKind::User { guest, .. } = &mut entries[0].kind {
        *guest = Some(sheprd_chat_protocol::Guest::new("Bob", "tma"));
    }
    assert!(read(&entries).line(EntryId(10)).is_none());
}

#[test]
fn an_open_run_stays_open_as_it_grows_and_only_what_changed_redraws() {
    let mut updates = Updates::default();
    let mut open = HashSet::new();
    let mut entries = turn(10, &news(7, PASSED), "One.");
    sync(&mut updates, &entries, &mut open);
    open.insert(EntryId(10));
    entries.extend(turn(20, &news(7, PASSED), "Two."));
    let changed = sync(&mut updates, &entries, &mut open);
    assert_eq!(open, HashSet::from([EntryId(20)]));
    assert_eq!(changed, [10, 11, 12, 20, 22].map(EntryId));
    assert!(sync(&mut updates, &entries, &mut open).is_empty());
    open.clear();
    entries.extend(turn(30, &news(7, PASSED), "Three."));
    sync(&mut updates, &entries, &mut open);
    assert!(open.is_empty(), "a closed run stays closed");
}
