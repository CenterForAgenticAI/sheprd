use super::*;
use core::prelude::v1::test;
use sheprd_chat_protocol::{NoticeLevel, Tool, ToolKind, ToolStatus, TurnEnd, TurnSummary};

fn entry(id: u64, kind: EntryKind) -> Entry {
    Entry {
        id: EntryId(id),
        kind,
    }
}

fn user(id: u64) -> Entry {
    entry(
        id,
        EntryKind::User {
            text: "Go".into(),
            files: 0,
            note: None,
            guest: None,
        },
    )
}

fn agent(id: u64) -> Entry {
    entry(id, EntryKind::Agent { text: "Hi".into() })
}

fn tool(id: u64, started_ms: Option<u64>) -> Entry {
    entry(
        id,
        EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content: Vec::new(),
            kind: ToolKind::Read,
            locations: Vec::new(),
            parent: None,
            started_ms,
            status: ToolStatus::InProgress,
            title: "Read".into(),
        }),
    )
}

fn end(id: u64, ended_ms: Option<u64>) -> Entry {
    entry(
        id,
        EntryKind::Turn(TurnSummary {
            model: None,
            duration_ms: 300,
            ended_ms,
            end: TurnEnd::Done,
            patch: None,
            tokens: None,
        }),
    )
}

fn running(started_ms: u64) -> Option<Turn> {
    Some(Turn {
        started_ms,
        automated: false,
        answered: false,
    })
}

fn seen(times: &[(u64, u64)]) -> Seen {
    Seen(times.iter().map(|&(id, at)| (EntryId(id), at)).collect())
}

#[test]
fn a_prompt_that_starts_a_turn_is_dated_by_its_start() {
    let none = Seen::default();
    let ended = [user(1), agent(2), end(3, Some(1_000))];
    assert_eq!(posted(&ended, 0, true, None, &none), Some(700));
    // The next turn runs already: it is not the one this prompt began.
    assert_eq!(posted(&ended, 0, true, running(9_000), &none), Some(700));
    let live = [user(1), agent(2)];
    assert_eq!(posted(&live, 0, true, running(500), &none), Some(500));
    assert_eq!(posted(&live, 0, true, None, &seen(&[(1, 40)])), Some(40));
    assert_eq!(posted(&live, 0, true, None, &none), None);
}

#[test]
fn a_prompt_whose_turn_was_cut_short_keeps_its_time() {
    let seen = seen(&[(1, 500)]);
    let cut = [user(1), user(2), end(3, Some(90_000))];
    assert_eq!(posted(&cut, 0, true, None, &seen), Some(500));
    assert_eq!(
        posted(&cut[..2], 0, true, running(89_700), &seen),
        Some(500)
    );
}

#[test]
fn a_prompt_that_joined_a_turn_is_never_dated_by_its_start() {
    let none = Seen::default();
    let joined = [user(1), user(2), tool(3, Some(800)), end(4, Some(1_000))];
    assert_eq!(posted(&joined, 1, false, None, &none), Some(800));
    assert_eq!(
        posted(&joined, 1, false, None, &seen(&[(2, 750)])),
        Some(750)
    );
    let quiet = [user(1), user(2), end(3, Some(1_000))];
    assert_eq!(posted(&quiet, 1, false, None, &none), Some(1_000));
    let live = [user(1), user(2)];
    assert_eq!(posted(&live, 1, false, running(500), &none), None);
}

#[test]
fn the_last_entry_is_dated_whatever_it_is() {
    let none = Seen::default();
    assert_eq!(latest(&[], None, &none), None);
    let ended = [user(1), agent(2), end(3, Some(1_000))];
    assert_eq!(latest(&ended, None, &none), Some(1_000));
    let notice = entry(
        4,
        EntryKind::Notice {
            answers: Vec::new(),
            details: None,
            level: NoticeLevel::Info,
            text: "Reconnected".into(),
        },
    );
    let noticed = [ended.to_vec(), vec![notice]].concat();
    assert_eq!(latest(&noticed, None, &none), None, "not the turn's end");
    assert_eq!(latest(&noticed, None, &seen(&[(4, 5_000)])), Some(5_000));
    let calling = [user(1), tool(2, Some(600))];
    assert_eq!(latest(&calling, running(500), &none), Some(600));
    let writing = [user(1), tool(2, Some(600)), agent(3)];
    assert_eq!(latest(&writing, running(500), &none), Some(600));
    assert_eq!(
        latest(&writing, running(500), &seen(&[(3, 900)])),
        Some(900)
    );
    let undated = [user(1), end(2, None)];
    assert_eq!(latest(&undated, None, &seen(&[(2, 70)])), Some(70));
    // The agent exited in the first turn, which so has no end.
    let cut = [user(1), tool(2, Some(100)), user(3)];
    assert_eq!(latest(&cut, None, &none), None);
    assert_eq!(latest(&cut, running(9_000), &none), Some(9_000));
    let fresh = [user(1)];
    assert_eq!(latest(&fresh, running(500), &none), Some(500));
}

#[test]
fn only_live_entries_are_dated_and_dropped_ones_forgotten() {
    let mut transcript = Transcript::new("Claude");
    let mut seen = Seen::default();
    transcript.status = Status::Starting;
    transcript.entries = vec![user(1)];
    let push = |entry| Change::Push { entry };
    seen.record(&push(user(1)), &transcript, true, 10);
    assert_eq!(seen.at(EntryId(1)), None, "a replayed message");
    transcript.status = Status::Working;
    transcript.entries.push(agent(2));
    seen.record(&push(agent(2)), &transcript, true, 20);
    let append = Change::Append {
        id: EntryId(2),
        text: "!".into(),
    };
    seen.record(&append, &transcript, true, 30);
    assert_eq!(seen.at(EntryId(2)), Some(30), "the last word counts");
    let replace = |entry| Change::Replace { entry };
    seen.record(&replace(agent(2)), &transcript, true, 35);
    assert_eq!(seen.at(EntryId(2)), Some(35), "a mirrored reply grew");
    seen.record(&replace(user(1)), &transcript, true, 36);
    seen.record(&replace(tool(5, None)), &transcript, true, 36);
    assert_eq!(seen.at(EntryId(1)), None);
    assert_eq!(seen.at(EntryId(5)), None);
    seen.record(&append, &transcript, false, 38);
    assert_eq!(seen.at(EntryId(2)), None, "grew while nobody watched");
    seen.record(&append, &transcript, true, 39);
    transcript.entries.remove(1);
    let truncate = Change::Truncate { before: EntryId(3) };
    seen.record(&truncate, &transcript, true, 40);
    assert_eq!(seen.at(EntryId(2)), None);
}
