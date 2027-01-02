use super::*;

mod mouse;
mod resting;

#[test]
fn a_terminal_read_failure_is_an_error_not_a_quit() {
    let failed = terminal_event(Ok(Err(std::io::Error::other("tty gone"))));
    assert!(matches!(failed, Err(crate::Error::TerminalInput(_))));
}

#[test]
fn a_closed_terminal_input_is_an_error_not_a_quit() {
    let closed = terminal_event(Err(crossbeam_channel::RecvError));
    assert!(matches!(
        closed,
        Err(crate::Error::TerminalInput(source)) if source.kind() == std::io::ErrorKind::UnexpectedEof
    ));
}

#[test]
fn a_terminal_event_passes_through() {
    assert!(matches!(
        terminal_event(Ok(Ok(Event::FocusGained))),
        Ok(Event::FocusGained)
    ));
}

#[test]
fn frame_interval_slows_down_while_a_native_client_is_attached() {
    assert_eq!(frame_interval("idle", 0, false), None);
    assert_eq!(frame_interval("idle", 1, false), None);
    assert_eq!(frame_interval("working", 0, false), Some(FRAME));
    assert_eq!(frame_interval("working", 1, false), Some(ATTACHED_FRAME));
}

/// The time left passes with the agent idle or waiting for an answer.
#[test]
fn a_countdown_moves_while_nothing_else_happens() {
    let mut view = View::default();
    assert!(!counting(&view));
    let mut limit = sheprd_chat_protocol::time_limit::TimeLimit {
        ends_ms: u64::MAX,
        reached: false,
    };
    view.transcript.time_limit = Some(limit);
    assert!(counting(&view));
    assert_eq!(rest_after(&view, "idle"), None);
    for status in ["idle", "blocked"] {
        assert_eq!(frame_interval(status, 0, true), Some(COUNTDOWN));
        assert_eq!(frame_interval(status, 1, true), Some(ATTACHED_FRAME));
    }
    assert_eq!(frame_interval("working", 0, true), Some(FRAME));
    limit.reached = true;
    view.transcript.time_limit = Some(limit);
    assert!(!counting(&view));
    assert!(rest_after(&view, "idle").is_some());
}

#[test]
fn the_closing_line_says_why_and_how_soon() {
    assert_eq!(
        closing_line(&Ended::Key(Quit::CtrlD), Duration::from_millis(420)),
        "sheprd-acp: the chat closed after 0.4s: Ctrl+D was pressed on an empty prompt"
    );
    assert_eq!(
        closing_line(&Ended::Session(ByeReason::Exiting), Duration::from_secs(3)),
        "sheprd-acp: the chat closed after 3.0s: the session is exiting"
    );
}
