use super::{
    overlay::{attach_with, open, poll},
    tool_pane, *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_client::ConnectTarget;

#[gpui::test]
fn live_tools_stay_collapsed_as_new_calls_arrive(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![tool_pane::read(1)];
    transcript.status = Status::Working;
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );

    assert!(cx.debug_bounds("chat-tools-call-1").is_some());
    let fold = cx.debug_bounds("chat-tools-live-fold").unwrap();
    cx.simulate_click(fold.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-tool-pane").is_none());

    send(
        &mut stream,
        &change(
            Change::Push {
                entry: tool_pane::read(2),
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |window, _| {
            window
                .chats
                .pane("w1:p1")
                .unwrap()
                .session
                .transcript()
                .entries
                .len()
                == 2
        })
    });
    assert!(cx.debug_bounds("chat-tool-pane").is_none());

    let fold = cx.debug_bounds("chat-tools-live-fold").unwrap();
    cx.simulate_click(fold.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-tools-call-2").is_some());
}

// Not on Windows: there the flood of writes never sees the window's link
// give up and blocks the pipe, so the test hangs until CI's job timeout.
// `link::a_window_that_falls_behind_is_cut_off` covers the overflow itself
// on every platform.
#[cfg(not(windows))]
#[gpui::test]
fn live_tools_stay_collapsed_across_overflow_reconnect_until_new_epoch(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let working = |entries| {
        let mut transcript = Transcript::new("Claude");
        transcript.entries = entries;
        transcript.status = Status::Working;
        transcript
    };
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(working(vec![tool_pane::read(1)])),
        },
        cx,
    );

    assert!(cx.debug_bounds("chat-tools-call-1").is_some());
    let fold = cx.debug_bounds("chat-tools-live-fold").unwrap();
    cx.simulate_click(fold.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-tool-pane").is_none());

    // Overrun the link buffer so the worker ends with Error::Overflow and
    // Session::lost clears the cursor while waiting for a fresh snapshot.
    for seq in 1..=(MAX_EVENTS as u64 + 8) {
        if write_frame(
            &mut stream,
            &change(
                Change::Status {
                    status: Status::Working,
                },
                cursor(1, seq),
            ),
        )
        .is_err()
        {
            break;
        }
    }
    assert!(!matches!(
        read_frame::<_, ClientMessage>(&mut stream),
        Ok(Some(_))
    ));
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |window, _| {
            window
                .chats
                .pane("w1:p1")
                .unwrap()
                .session
                .since()
                .is_none()
        })
    });
    assert!(cx.debug_bounds("chat-tool-pane").is_none());
    assert!(cx.debug_bounds("chat-tools-live-fold").is_some());

    // The next poll immediately dials again without a cursor for a snapshot.
    poll(&view, &program, cx);
    let (mut reconnected, hello) = program.accept();
    assert!(matches!(hello, ClientMessage::Hello { since: None, .. }));
    send(&mut reconnected, &welcome());
    let recovered = cursor(1, MAX_EVENTS as u64 + 10);
    send(
        &mut reconnected,
        &ServerMessage::Snapshot {
            cursor: recovered,
            transcript: Box::new(working(vec![tool_pane::read(1), tool_pane::read(2)])),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |window, _| {
            window.chats.pane("w1:p1").unwrap().session.since() == Some(recovered)
        })
    });
    assert!(cx.debug_bounds("chat-tool-pane").is_none());
    assert!(cx.debug_bounds("chat-tools-live-fold").is_some());

    // Once a different session epoch is confirmed, the collapsed choice resets.
    let next_session = cursor(2, 0);
    send(
        &mut reconnected,
        &ServerMessage::Snapshot {
            cursor: next_session,
            transcript: Box::new(working(vec![tool_pane::read(3)])),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |window, _| {
            window.chats.pane("w1:p1").unwrap().session.since() == Some(next_session)
        })
    });
    assert!(cx.debug_bounds("chat-tool-pane").is_some());
    assert!(cx.debug_bounds("chat-tools-call-3").is_some());
}
