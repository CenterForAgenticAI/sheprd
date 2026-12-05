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
use sheprd_core_client::{
    Error, Method,
    reply::{Failed, Replied, SendGate},
};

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

fn failed(error: Error, sending: bool) -> Result<Replied, Failed> {
    Err(Failed { error, sending })
}

/// Notes are kept for `browser feedback` unless the agent took them or may
/// have: only a failure once the text went to the core can hide a send.
#[gpui::test]
fn only_notes_that_never_went_to_the_core_are_kept(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let blocked = || Error::Refused {
        method: Method::TerminalSend,
        kind: Some(sheprd_core_client::wire::BLOCKED.into()),
        message: "blocked".into(),
    };
    for (sent, kept) in [
        (Ok(Replied::Sent), false),
        (Ok(Replied::Gone), true),
        (failed(blocked(), false), true),
        // The core went away while the agent still worked: never sent.
        (failed(Error::Lost, false), true),
        // Lost after the send: it may have been typed.
        (failed(Error::Lost, true), false),
        (failed(Error::Timeout(Method::TerminalSend), true), false),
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

/// An agent that starts waiting in `browser feedback --wait` while its
/// notes wait to be typed takes them back from the typing, which then never
/// sends them, and gets them there.
#[gpui::test]
fn a_waiting_agent_takes_notes_that_were_waiting_to_be_typed(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let target = key("core:t1");
    view.update(cx, |view, cx| {
        view.deliveries
            .typing
            .push(core::Typing::for_test(target.clone(), None));
        view.poll_deliveries(cx);
        assert!(view.deliveries.typing[0].waiting());
        cx.default_global::<Feedback>()
            .set_waiting(vec![target.clone()]);
        view.poll_deliveries(cx);
        let typing = &view.deliveries.typing[0];
        assert!(!typing.waiting());
        assert!(
            !typing.gate_for_test().open(),
            "a batch taken back is never sent"
        );
        let batch = crate::browser::Batch {
            target: target.clone(),
            text: "Picked: B\n".into(),
        };
        view.core_notes_taken(failed(Error::Stopped, false), batch, None, cx);
        let feedback = cx.default_global::<Feedback>();
        feedback.set_waiting(Vec::new());
        assert!(feedback.take(&target).is_some());
    });
}

/// A tab withdraws a batch waiting for its herdr-core agent; once the batch
/// went to the core, it is no longer offered for withdrawal.
#[test]
fn a_batch_is_withdrawn_only_before_it_goes_to_the_core() {
    let mut send = PendingSend::default();
    let (id, pending) = send.start().unwrap();
    let mut deliveries = Deliveries::default();
    deliveries
        .typing
        .push(core::Typing::for_test(key("core:t1"), Some(pending)));
    assert_eq!(send.queued(&deliveries, None), Some(Queued::UntilIdle));
    assert_eq!(send.withdraw(&mut deliveries, None), Some(id));
    assert!(
        !deliveries.typing[0].gate_for_test().open(),
        "withdrawn: never sent"
    );

    let mut send = PendingSend::default();
    let (_, pending) = send.start().unwrap();
    let mut deliveries = Deliveries::default();
    deliveries
        .typing
        .push(core::Typing::for_test(key("core:t1"), Some(pending)));
    assert!(deliveries.typing[0].gate_for_test().open());
    assert_eq!(send.queued(&deliveries, None), None);
    assert_eq!(send.withdraw(&mut deliveries, None), None);
}

/// A send the core refused, because the agent went back to work, leaves the
/// batch unsent: a waiting agent or Withdraw can still take it back.
#[test]
fn a_refused_send_can_still_be_taken_back() {
    let mut send = PendingSend::default();
    let (id, pending) = send.start().unwrap();
    let mut deliveries = Deliveries::default();
    deliveries
        .typing
        .push(core::Typing::for_test(key("core:t1"), Some(pending)));
    let gate = deliveries.typing[0].gate_for_test();
    assert!(gate.open());
    assert_eq!(send.queued(&deliveries, None), None);
    gate.reopen();
    assert_eq!(send.queued(&deliveries, None), Some(Queued::UntilIdle));
    assert_eq!(send.withdraw(&mut deliveries, None), Some(id));
    assert!(!gate.open());
}

/// Whatever the worker reports for a withdrawn batch, even that the agent
/// left, the notes are not kept: the tab took them back.
#[gpui::test]
fn a_withdrawn_batch_is_never_kept(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let target = key("core:t1");
    view.update(cx, |view, cx| {
        let mut send = PendingSend::default();
        let (_, pending) = send.start().unwrap();
        view.deliveries
            .typing
            .push(core::Typing::for_test(target.clone(), Some(pending)));
        assert!(send.withdraw(&mut view.deliveries, None).is_some());
        let batch = crate::browser::Batch {
            target: target.clone(),
            text: "Picked: B\n".into(),
        };
        view.core_typing_done(0, Ok(Replied::Gone), batch, cx);
        assert!(view.deliveries.typing.is_empty());
        assert!(
            !cx.try_global::<Feedback>()
                .is_some_and(|feedback| feedback.has(&target))
        );
    });
}
