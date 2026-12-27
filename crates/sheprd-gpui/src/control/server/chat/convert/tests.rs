//! What a caller hears; how a window reports a move's end is tested in
//! `chat/tests/convert.rs`.

use super::*;
use crate::sidebar::layout_tests::fixture_window;
use sheprd_chat_protocol::Agent;
use std::sync::mpsc::{SyncSender, sync_channel};

fn code(response: Option<Response>) -> Option<ErrorCode> {
    match response {
        Some(Response::Error { code, .. }) => Some(code),
        _ => None,
    }
}

fn moving() -> (Moving, SyncSender<Result<(), ConvertError>>) {
    let (report, ended) = sync_channel(1);
    let moving = Moving {
        agent: "claude".into(),
        ended,
        pane_id: "w1:p1".into(),
    };
    (moving, report)
}

#[gpui::test]
fn converting_needs_chats_on(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| view.config.features.acp_chats = false);
    cx.cx.update(|cx| {
        let off = Moving::start(&Caller::default(), None, cx).err();
        assert_eq!(code(off), Some(ErrorCode::Unsupported));
    });
}

#[test]
fn a_refusal_found_after_the_move_started_is_the_answer() {
    for (error, expected) in [
        (
            convert::Error::NoArguments(Agent::Claude),
            ErrorCode::Unsupported,
        ),
        (convert::Error::Busy(Agent::Claude), ErrorCode::Busy),
    ] {
        let (moving, report) = moving();
        assert_eq!(moving.poll(), None, "no success while the worker checks");
        report.send(Err(error.into())).unwrap();
        assert_eq!(code(moving.poll()), Some(expected));
    }
}

#[test]
fn success_is_told_once_the_agent_continues() {
    let (moving, report) = moving();
    report.send(Ok(())).unwrap();
    assert_eq!(
        moving.poll(),
        Some(Response::Chat {
            reply: Reply::Converting {
                agent: "claude".into(),
                pane_id: "w1:p1".into(),
            }
        })
    );
}

#[test]
fn a_window_that_closes_ends_the_wait() {
    let (moving, report) = moving();
    drop(report);
    assert_eq!(code(moving.poll()), Some(ErrorCode::NoWindow));
}
