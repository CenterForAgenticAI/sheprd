#![allow(clippy::unwrap_used)]
//! Notes for an agent in a herdr-core terminal are typed in through its
//! core, not only kept for `browser feedback`.

use super::*;
use crate::{
    browser::{Location, Store},
    core_terminals::{WORKSPACE, panes::Panes},
    sidebar::layout_tests::fixture_window,
};
use gpui::TestAppContext;
use sheprd_backend::{RunState, TerminalId, TerminalInfo};
use sheprd_core_client::reply::Replied;

fn running(id: &str, agent: Option<AgentStatus>) -> TerminalInfo {
    TerminalInfo {
        agent: agent.unwrap_or(AgentStatus::Unknown),
        cwd: None,
        foreground: None,
        id: TerminalId::new(id).unwrap(),
        labels: Default::default(),
        name: None,
        reporter: agent.map(|_| "claude".into()),
        state: RunState::Running,
        title: None,
    }
}

#[gpui::test]
fn an_agent_in_a_core_tab_is_typed_into(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        let mut shown = Vec::new();
        for id in ["t1", "t2"] {
            let terminal = TerminalId::new(id).unwrap();
            let location = Location::core_terminal(Panes::single(terminal.clone()), false);
            let tab = Store::update(cx, |store| {
                store.open(scope.clone(), WORKSPACE, Some(location), None)
            })
            .unwrap();
            view.core_terminals
                .show_for_test(tab, Panes::single(terminal), false, Vec::new());
            shown.push(tab);
        }
        view.core_terminals.list_local_for_test(vec![
            running("t1", Some(AgentStatus::Idle)),
            running("t2", None),
        ]);
        let key = |pane: &str| FeedbackKey {
            scope: scope.clone(),
            pane_id: pane.into(),
        };
        let agent = view.core_agent(&key("core:t1")).unwrap();
        assert_eq!(agent.terminal.as_str(), "t1");
        assert_eq!(agent.agent, "claude");
        // A shell, a terminal no tab holds, a tmux pane, and the same
        // terminal under another daemon are not typed into.
        assert_eq!(view.core_agent(&key("core:t2")), None);
        assert_eq!(view.core_agent(&key("core:t9")), None);
        assert_eq!(
            view.core_agent(&key("core:tmux-0123abcd-0123-4567-89ab-0123456789ab")),
            None
        );
        let elsewhere = FeedbackKey {
            scope: crate::browser::Scope::local(std::path::Path::new("/other.sock")),
            pane_id: "core:t1".into(),
        };
        assert_eq!(view.core_agent(&elsewhere), None);
    });
}

#[gpui::test]
fn notes_a_core_agent_did_not_take_are_kept_for_feedback(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    for (sent, kept) in [
        (Ok(Replied::Sent), false),
        (Ok(Replied::Gone), true),
        (
            Err(sheprd_core_client::Error::Refused {
                method: sheprd_core_client::Method::TerminalSend,
                kind: Some(sheprd_core_client::wire::BLOCKED.into()),
                message: "blocked".into(),
            }),
            true,
        ),
    ] {
        let target = key("core:t1");
        view.update(cx, |view, cx| {
            let batch = crate::browser::Batch {
                target: target.clone(),
                text: "Picked: B\n".into(),
            };
            view.core_notes_taken(sent, batch, None, cx);
        });
        let held = view.update(cx, |_, cx| {
            cx.try_global::<Feedback>()
                .is_some_and(|feedback| feedback.has(&target))
        });
        assert_eq!(held, kept);
        view.update(cx, |_, cx| {
            cx.default_global::<Feedback>().take(&target);
        });
    }
}

#[test]
fn only_a_lost_or_late_answer_may_have_typed_the_notes() {
    use sheprd_core_client::{Error, Method};
    for maybe in [
        Error::Lost,
        Error::Io(std::io::ErrorKind::BrokenPipe.into()),
        Error::Timeout(Method::TerminalSend),
    ] {
        assert!(core::may_have_sent(&maybe), "{maybe:?}");
    }
    for never in [
        Error::Stopped,
        Error::Busy,
        Error::Timeout(Method::TerminalList),
        Error::Refused {
            method: Method::TerminalSend,
            kind: Some(sheprd_core_client::wire::BLOCKED.into()),
            message: "blocked".into(),
        },
    ] {
        assert!(!core::may_have_sent(&never), "{never:?}");
    }
}

/// An agent that starts waiting in `browser feedback --wait` while its
/// notes wait to be typed takes them there: the typing is stopped, and the
/// stopped batch is kept for the wait.
#[gpui::test]
fn a_waiting_agent_takes_notes_that_were_waiting_to_be_typed(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let target = key("core:t1");
    let stop = view.update(cx, |view, cx| {
        let (typing, stop) = core::Typing::for_test(target.clone());
        view.deliveries.typing.push(typing);
        view.poll_deliveries(cx);
        assert!(!stop.load(std::sync::atomic::Ordering::Acquire));
        cx.default_global::<Feedback>()
            .set_waiting(vec![target.clone()]);
        view.poll_deliveries(cx);
        stop
    });
    assert!(stop.load(std::sync::atomic::Ordering::Acquire));
    view.update(cx, |view, cx| {
        let batch = crate::browser::Batch {
            target: target.clone(),
            text: "Picked: B\n".into(),
        };
        view.core_notes_taken(Err(sheprd_core_client::Error::Stopped), batch, None, cx);
        let feedback = cx.default_global::<Feedback>();
        feedback.set_waiting(Vec::new());
        assert!(feedback.take(&target).is_some());
    });
}

/// A send whose answer was lost may have been typed: no second copy waits
/// for `browser feedback`.
#[gpui::test]
fn notes_that_may_have_been_typed_are_not_offered_again(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let target = key("core:t1");
    view.update(cx, |view, cx| {
        let batch = crate::browser::Batch {
            target: target.clone(),
            text: "Picked: B\n".into(),
        };
        view.core_notes_taken(Err(sheprd_core_client::Error::Lost), batch, None, cx);
        assert!(
            !cx.try_global::<Feedback>()
                .is_some_and(|feedback| feedback.has(&target))
        );
    });
}
