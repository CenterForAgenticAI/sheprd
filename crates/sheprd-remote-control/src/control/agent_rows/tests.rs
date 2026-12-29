use super::{text::plain, *};
use sheprd_chat_protocol::{Entry, EntryId, Status, Turn};

fn row() -> AgentRow {
    AgentRow {
        pane: "p1".into(),
        title: "Fix the rail".into(),
        preview: Some("Old".into()),
        mark: Mark::None,
        place: None,
        terminal: false,
        state: State::Working,
        status: AgentStatus::Working,
        failure: None,
        running: 0,
        turn_started_ms: Some(1),
        answered_ms: Some(5),
        pull_request: None,
        unopened: false,
        labels: Vec::new(),
    }
}

fn transcript(answer: &str) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::Agent {
            text: answer.into(),
        },
    }];
    transcript
}

#[test]
fn inline_markdown_reads_as_words_with_its_code_marked() {
    let shown = plain("**Done:** ran `cargo test` in [the *repo*](https://x.y/z).");
    assert_eq!(shown.text, "Done: ran cargo test in the repo.");
    let (start, end) = shown.code[0];
    let code: String = shown
        .text
        .chars()
        .skip(start - 1)
        .take(end + 1 - start)
        .collect();
    assert_eq!(code, "cargo test");
    // Marks without a pair, and underscores inside a name, are text.
    for text in [
        "2 * 3 * 4",
        "snake_case_name",
        "a ` b",
        "[x] done",
        "**open",
        "é_ü_ö",
    ] {
        assert_eq!(plain(text).text, text);
    }
    assert_eq!(plain("## Plan \\*now\\*").text, "Plan *now*");
}

#[test]
fn a_row_line_drops_what_only_a_chat_draws() {
    assert_eq!(
        text::row_line(":::slam Tests :big[pass] ::: ::confetti ::next Commit it"),
        "Tests pass"
    );
    assert_eq!(
        text::row_line("Keep `:big[x]` and std::fmt"),
        "Keep `:big[x]` and std::fmt"
    );
}

#[test]
fn a_row_follows_the_chat_an_app_is_attached_to() {
    let mut row = row();
    row.follow(&transcript("All **green**."));
    assert_eq!(row.preview.as_deref(), Some("All **green**."));
    assert_eq!((row.state, row.status), (State::Idle, AgentStatus::Idle));
    assert_eq!((row.turn_started_ms, row.answered_ms), (None, Some(5)));

    let mut working = transcript("Looking");
    working.status = Status::Working;
    working.turn = Some(Turn {
        started_ms: 9,
        automated: false,
        answered: false,
    });
    row.follow(&working);
    assert_eq!(
        (row.state, row.status),
        (State::Working, AgentStatus::Working)
    );
    assert_eq!(row.turn_started_ms, Some(9));
}

#[test]
fn a_summary_asked_for_holds_until_the_next_answer() {
    let mut row = row();
    row.mark = Mark::Summary;
    row.follow(&transcript("Newer words"));
    assert_eq!(
        (row.mark, row.preview.as_deref()),
        (Mark::Summary, Some("Old"))
    );
}

#[test]
fn what_another_computer_sends_is_bounded() {
    let mut bad = row();
    bad.pane = String::new();
    let mut long = row();
    long.title = "x\u{1b}\n".repeat(1000);
    let rows = AgentRows {
        computer: "stu\ndio".into(),
        rows: vec![bad, long],
    }
    .bounded();
    assert_eq!((rows.computer.as_str(), rows.rows.len()), ("stu dio", 1));
    assert!(rows.rows[0].title.chars().count() <= MAX_TEXT);
    assert!(!rows.rows[0].title.contains('\u{1b}'));
}

#[test]
fn a_state_this_build_does_not_know_still_reads() {
    let json = r#"{"pane":"p","title":"t","state":"dreaming","mark":"new","status":"idle"}"#;
    let row: AgentRow = serde_json::from_str(json).unwrap();
    assert_eq!((row.state, row.mark), (State::Other, Mark::None));
}
