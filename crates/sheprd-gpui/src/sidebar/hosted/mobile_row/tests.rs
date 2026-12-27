use super::*;
use sheprd_remote_control::control::agent_rows::AgentRows;

const NOW: u64 = 1_790_000_000_000;

fn answered(ms_ago: u64) -> AgentRow {
    serde_json::from_value(json!({
        "pane": "p0", "title": "Fix `it`", "preview": "Done.", "place": "calm star",
        "state": "idle", "status": "idle", "answered_ms": NOW - ms_ago,
        "pull_request": { "number": 7, "tone": "merged" },
    }))
    .unwrap()
}

fn drawn(row: AgentRow, unread: bool) -> Value {
    state(row, "studio", unread, &Theme::default(), NOW)
}

#[test]
fn a_finished_chat_reads_as_on_the_phone() {
    let row = drawn(answered(6 * MINUTE_MS), true);
    assert_eq!(row["title"], "Fix it");
    assert_eq!(row["title_code"], json!([[5, 6]]));
    assert_eq!(row["clock"], "6m ago");
    assert_eq!(row["time"], Value::Null, "the status line has it");
    assert_eq!(row["finished"], true);
    assert_eq!(row["computer"], "studio");
    assert_eq!(row["pr"]["number"], 7);
    assert_eq!(row["pr"]["tone"], "merged");
}

#[test]
fn the_time_moves_to_the_title_when_the_status_line_has_none() {
    let mut row = answered(26 * MINUTE_MS);
    row.running = 2;
    let row = drawn(row, false);
    assert_eq!(row["clock"], Value::Null);
    assert_eq!(row["time"], "26m");
    assert_eq!(row["status"], "working", "what it started still runs");

    let mut terminal = answered(26 * MINUTE_MS);
    terminal.terminal = true;
    let terminal = drawn(terminal, false);
    assert_eq!(
        terminal["title"], "Fix `it`",
        "a terminal's words are not Markdown"
    );
    assert_eq!(terminal["time"], "26m");
}

#[test]
fn times_shorten_with_age() {
    assert_eq!(ago(0), "just now");
    assert_eq!(ago(2 * HOUR_MS), "2h ago");
    assert_eq!(elapsed(5_000), "<1m");
    assert_eq!(elapsed(62 * MINUTE_MS), "1h 2m");
    assert_eq!(label(NOW - 3 * HOUR_MS, NOW).as_deref(), Some("3h"));
    assert_eq!(label(NOW - 2 * DAY_MS, NOW).map(|day| day.len()), Some(3));
}

#[test]
fn the_windows_newer_status_wins_until_the_daemon_answers() {
    let row = at(answered(0), AgentStatus::Working);
    assert_eq!(row.state, State::Working);
    let row = at(row, AgentStatus::Done);
    assert_eq!(row.state, State::Idle);
    assert_eq!(at(row, AgentStatus::Blocked).state, State::NeedsYou);
}

#[test]
fn a_terminals_screen_shows_while_no_phone_has_the_daemon_read_it() {
    let screen = RowPreview {
        text: Some("Run pnpm lint".into()),
        ..RowPreview::default()
    };
    let mut row = answered(0);
    row.preview = None;
    let chat = with_screen(row.clone(), Some(&screen));
    assert_eq!(chat.preview, None, "a chat's screen is its composer");
    row.terminal = true;
    let read = with_screen(row.clone(), Some(&screen));
    assert_eq!(read.preview.as_deref(), Some("Run pnpm lint"));
    row.preview = Some("Done.".into());
    let sent = with_screen(row, Some(&screen));
    assert_eq!(sent.preview.as_deref(), Some("Done."));
}

/// The daemon's row is drawn over what the window scraped, and a new answer
/// builds the state again.
#[gpui::test]
fn agents_carry_their_daemons_row(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    view.update(cx, |view, cx| {
        view.config.features.moonframe_layouts = true;
        view.live.snapshot = Some(Arc::new(crate::sidebar::layout_tests::snapshot(2)));
        let before = view.hosted_stamp(cx);
        AgentRowSets::answer_for_tests(
            cx,
            crate::endpoint::LOCAL,
            AgentRows {
                computer: "framework".into(),
                rows: vec![answered(0)],
            },
        );
        assert!(view.hosted_stamp(cx) != before, "a new answer is drawn");
        let state = view.hosted_state(cx);
        let row = |pane: &str| {
            let agents = state.main["agents"].as_array().unwrap();
            let agent = agents.iter().find(|agent| agent["pane"] == pane).unwrap();
            agent["row"].clone()
        };
        assert_eq!(row("p0")["title"], "Fix it");
        assert_eq!(row("p0")["computer"], "framework");
        assert_eq!(row("p1")["preview"], Value::Null, "one it did not list");
        assert!(!row("p1")["title"].as_str().unwrap().is_empty());
    });
}
