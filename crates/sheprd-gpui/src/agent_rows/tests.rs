use super::*;

const ANSWER: &[u8] =
    br#"{"computer":"studio","rows":[{"pane":"p1","title":"Fix it","status":"idle"}]}"#;

#[test]
fn a_host_with_no_daemon_prints_nothing_and_bad_answers_are_refused() {
    assert!(sync::parse(b"\n").unwrap().is_none());
    assert!(matches!(sync::parse(b"usage"), Err(Error::Answer(_))));
    assert_eq!(sync::parse(ANSWER).unwrap().unwrap().rows.len(), 1);
}

#[test]
fn a_change_of_state_asks_sooner_than_the_interval() {
    let ago = |ago| Instant::now().checked_sub(ago);
    assert!(Link::default().due(REMOTE_INTERVAL));
    let asked = |changed, running| Link {
        last: ago(SETTLE),
        running,
        states: HashMap::new(),
        changed,
    };
    assert!(!asked(None, false).due(REMOTE_INTERVAL));
    assert!(!asked(Some(Instant::now()), false).due(REMOTE_INTERVAL));
    assert!(asked(ago(SETTLE), false).due(REMOTE_INTERVAL));
    assert!(!asked(ago(SETTLE), true).due(REMOTE_INTERVAL));
}

#[gpui::test]
fn rows_belong_to_their_device_and_outlast_a_failed_read(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        AgentRowSets::install(cx);
        AgentRowSets::answered(cx, "studio", sync::parse(ANSWER));
        AgentRowSets::answered(cx, "studio", Err(Error::Unsupported));
        let sets = AgentRowSets::current(cx);
        assert_eq!(sets.row("studio", "p1").unwrap().title, "Fix it");
        assert_eq!(sets.computer("studio"), Some("studio"));
        assert!(sets.row("local", "p1").is_none());

        AgentRowSets::answered(cx, "studio", Ok(None));
        assert!(AgentRowSets::current(cx).row("studio", "p1").is_none());
    });
}
