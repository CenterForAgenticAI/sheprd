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
