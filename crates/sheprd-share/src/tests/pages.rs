use sheprd_chat_protocol::{Cursor, Entry, EntryId, EntryKind, sharing::Update};

use crate::{
    Content, Error, Guest, History,
    tests::{Fixture, agent, snapshot},
};

fn page(update: Update) -> (Cursor, Vec<Entry>, bool) {
    match update {
        Update::Page {
            cursor,
            entries,
            more,
        } => (cursor, entries, more),
        other => panic!("expected a page, got {other:?}"),
    }
}

fn texts(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match &entry.kind {
            EntryKind::Agent { text } => text.clone(),
            other => panic!("unexpected entry {other:?}"),
        })
        .collect()
}

/// Every page before the oldest entry held, as a guest would ask for them.
fn walk(f: &mut Fixture, guest: &Guest, cursor: Cursor, held: &[Entry]) -> Vec<Entry> {
    let mut all = held.to_vec();
    loop {
        let before = all.first().unwrap().id;
        let (same, entries, more) = page(f.request(guest, Some(cursor), Some(before), 0).unwrap());
        assert_eq!(same, cursor, "a page does not move the cursor");
        assert!(entries.iter().all(|e| e.id < before));
        all.splice(0..0, entries);
        if !more {
            return all;
        }
    }
}

fn long(f: &mut Fixture, count: u64) {
    for n in 0..count {
        f.push(10 + n, agent(&format!("message {n}")));
    }
}

#[test]
fn pages_reach_every_shared_entry_before_the_live_window() {
    let mut f = Fixture::new();
    long(&mut f, 700);
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    assert!(window.truncated);
    assert!(window.entries.len() < 700);

    let all = walk(&mut f, &guest, cursor, &window.entries);
    let expected: Vec<_> = (0..700).map(|n| format!("message {n}")).collect();
    assert_eq!(texts(&all), expected);
    assert!(all.windows(2).all(|pair| pair[0].id < pair[1].id));
    assert!(all.iter().all(|e| e.id.0 > 0));
}

#[test]
fn pages_stop_at_the_share_boundary_and_keep_hidden_content_out() {
    let mut f = Fixture::new();
    long(&mut f, 5);
    let (_, guest) = f.share(History::FromNow, Content { tools: false });
    f.push(
        100,
        EntryKind::Thought {
            text: "private thought".into(),
        },
    );
    for n in 0..300 {
        f.push(200 + n, agent(&format!("after {n}")));
    }
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    let all = walk(&mut f, &guest, cursor, &window.entries);
    let expected: Vec<_> = (0..300).map(|n| format!("after {n}")).collect();
    assert_eq!(texts(&all), expected);
}

#[test]
fn a_stale_cursor_gets_the_live_view_instead_of_a_page() {
    let mut f = Fixture::new();
    long(&mut f, 300);
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (stale, window) = snapshot(f.read(&guest, None, 0).unwrap());
    f.push(1000, agent("newer"));
    let Update::Changes { cursor, .. } = f.read(&guest, Some(stale), 0).unwrap() else {
        panic!("expected changes");
    };
    let before = window.entries[0].id;
    let (resent, view) = snapshot(f.request(&guest, Some(stale), Some(before), 0).unwrap());
    assert_eq!(resent, cursor);
    // The window slid by one entry; the IDs it kept are unchanged.
    assert_eq!(view.entries[0].id, EntryId(before.0 + 1));
    // With the cursor caught up, the same anchor pages.
    let (_, entries, _) = page(f.request(&guest, Some(cursor), Some(before), 0).unwrap());
    assert_eq!(texts(&entries)[0], "message 0");
}

#[test]
fn entries_that_leave_the_window_keep_their_ids_for_later_pages() {
    let mut f = Fixture::new();
    long(&mut f, 300);
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    let first = window.entries[0].clone();
    let (_, older, _) = page(f.request(&guest, Some(cursor), Some(first.id), 0).unwrap());

    for n in 0..100 {
        f.push(2000 + n, agent(&format!("later {n}")));
    }
    let mut client = window.clone();
    let cursor = match f.read(&guest, Some(cursor), 0).unwrap() {
        Update::Changes { cursor, changes } => {
            for change in changes {
                client.apply(&change).unwrap();
            }
            cursor
        }
        other => panic!("expected changes, got {other:?}"),
    };
    assert!(client.entries[0].id > first.id, "the window slid forward");

    // A guest that kept what slid out pages on from its oldest entry, and
    // a page from an entry it already had repeats the same IDs.
    let again = page(f.request(&guest, Some(cursor), Some(first.id), 0).unwrap()).1;
    assert_eq!(again, older);
    let held: Vec<_> = older.iter().chain(&window.entries).cloned().collect();
    let all = walk(&mut f, &guest, cursor, &held);
    assert_eq!(
        texts(&all[..300]),
        (0..300).map(|n| format!("message {n}")).collect::<Vec<_>>()
    );
    assert!(all.windows(2).all(|pair| pair[0].id < pair[1].id));
}

#[test]
fn unknown_anchors_are_refused_and_vanished_ones_end_the_history() {
    let mut f = Fixture::new();
    long(&mut f, 300);
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    let last = window.entries.last().unwrap().id;
    assert!(matches!(
        f.request(&guest, Some(cursor), Some(EntryId(last.0 + 1)), 0),
        Err(Error::Source)
    ));

    // A fresh view after the refusal; then the source drops its oldest half.
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    let (_, older, _) = page(
        f.request(&guest, Some(cursor), Some(window.entries[0].id), 0)
            .unwrap(),
    );
    f.transcript.entries.drain(..150);
    f.cursor.seq += 1;
    let cursor = match f.read(&guest, Some(cursor), 0).unwrap() {
        Update::Snapshot { cursor, .. } | Update::Changes { cursor, .. } => cursor,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        page(
            f.request(&guest, Some(cursor), Some(older[0].id), 0)
                .unwrap()
        ),
        (cursor, Vec::new(), false)
    );
}

#[test]
fn an_empty_share_has_no_history() {
    let mut f = Fixture::new();
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    assert!(window.entries.is_empty());
    assert_eq!(
        page(
            f.request(&guest, Some(cursor), Some(EntryId(5)), 0)
                .unwrap()
        ),
        (cursor, Vec::new(), false)
    );
}

#[test]
fn a_card_sees_every_shared_entry_through_the_same_filter_and_boundary() {
    let mut f = Fixture::new();
    long(&mut f, 5);
    f.push(
        50,
        EntryKind::Thought {
            text: "private thought".into(),
        },
    );
    for n in 0..700 {
        f.push(100 + n, agent(&format!("after {n}")));
    }
    let view =
        crate::projection::shared(&f.transcript, Some(EntryId(14)), Content { tools: false });
    assert_eq!(view.entries.len(), 700);
    assert!(view.session.is_none());
    // As a guest gets it: a debug print also names every field.
    let sent = serde_json::to_string(&view).unwrap();
    assert!(sent.contains("after 699"));
    assert!(!sent.contains("private"));
}

#[test]
fn a_window_that_jumps_past_unshared_entries_starts_a_view_that_reaches_them() {
    let mut f = Fixture::new();
    long(&mut f, 50);
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (cursor, window) = snapshot(f.read(&guest, None, 0).unwrap());
    assert_eq!(window.entries.len(), 50);
    // More arrive than the window holds before the next read.
    for n in 0..600 {
        f.push(1000 + n, agent(&format!("later {n}")));
    }
    let (fresh, view) = snapshot(f.read(&guest, Some(cursor), 0).unwrap());
    assert_ne!(fresh.epoch, cursor.epoch, "a new view, not changes");
    let all = walk(&mut f, &guest, fresh, &view.entries);
    assert_eq!(all.len(), 650, "every shared entry is reachable again");
    assert!(all.windows(2).all(|pair| pair[0].id < pair[1].id));
}

#[test]
fn a_window_that_only_slides_keeps_its_view() {
    let mut f = Fixture::new();
    long(&mut f, 300);
    let (_, guest) = f.share(History::All, Content { tools: false });
    let (cursor, _) = snapshot(f.read(&guest, None, 0).unwrap());
    f.push(5000, agent("one more"));
    assert!(matches!(
        f.read(&guest, Some(cursor), 0).unwrap(),
        Update::Changes { .. }
    ));
}
