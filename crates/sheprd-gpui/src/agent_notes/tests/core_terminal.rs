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
