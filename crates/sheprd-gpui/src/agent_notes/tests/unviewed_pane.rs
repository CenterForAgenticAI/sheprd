#![allow(clippy::unwrap_used)]
//! Herdr 1 drops input for a pane its client does not view, so notes for
//! an agent in another tab wait for it to come into view before they are
//! pasted: otherwise the paste is lost and only a second Send arrives.

use super::*;
use crate::sidebar::layout_tests::fixture_window;
use gpui::{Entity, TestAppContext, VisualTestContext};

/// A snapshot where pane `w0:p1` runs an idle agent in tab `tab`, while the
/// client views `focused`.
fn snapshot(tab: &str, focused: Option<&str>, zoomed: bool) -> ClientShellSnapshot {
    let mut shown = serde_json::to_value(crate::sidebar::layout_tests::snapshot(1)).unwrap();
    shown["panes"] = serde_json::json!([
        {
            "pane_id": "w0:p0", "workspace_id": "w0", "tab_id": tab, "label": null,
            "cwd": null, "foreground_cwd": null, "focused": true,
            "right_click_passthrough": false
        },
        {
            "pane_id": "w0:p1", "workspace_id": "w0", "tab_id": tab, "label": null,
            "cwd": null, "foreground_cwd": null, "focused": false,
            "right_click_passthrough": false
        }
    ]);
    shown["agents"] = serde_json::json!([{
        "pane_id": "w0:p1", "workspace_id": "w0", "tab_id": tab, "name": "claude",
        "display_agent": "Claude Code", "agent": "claude", "title": null,
        "terminal_title": null, "terminal_title_stripped": null,
        "agent_status": "idle", "state_change_seq": 0, "state_labels": [],
        "tokens": [], "focused": false
    }]);
    for entry in shown["tabs"].as_array_mut().unwrap() {
        entry["zoomed"] = serde_json::json!(zoomed && entry["tab_id"] == tab);
    }
    shown["focused_workspace_id"] = serde_json::json!("w0");
    shown["focused_tab_id"] = serde_json::json!(focused);
    shown["focused_pane_id"] = serde_json::json!("w0:p0");
    serde_json::from_value(shown).unwrap()
}

#[test]
fn herdr_takes_input_only_for_a_pane_in_the_tab_its_client_views() {
    assert!(views(&snapshot("t0", Some("t0"), false), "w0:p1"));
    assert!(!views(&snapshot("t1", Some("t0"), false), "w0:p1"));
    // A zoomed tab takes input for its focused pane only.
    assert!(!views(&snapshot("t0", Some("t0"), true), "w0:p1"));
    assert!(views(&snapshot("t0", Some("t0"), true), "w0:p0"));
    // A snapshot that names no tab is trusted.
    assert!(views(&snapshot("t1", None, false), "w0:p1"));
    assert!(!views(&snapshot("t0", Some("t0"), false), "w0:p9"));
}

fn set_snapshot(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
    shown: ClientShellSnapshot,
) {
    view.update(cx, |view, _| {
        let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
        view.live.snapshot = Some(Arc::new(ClientShellSnapshot {
            boot_id: boot,
            ..shown
        }));
    });
}

#[gpui::test]
fn notes_for_an_agent_in_another_tab_wait_for_it_to_be_viewed(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    set_snapshot(&view, cx, snapshot("t1", Some("t0"), false));
    let target = view.read_with(cx, |view, _| FeedbackKey {
        scope: crate::browser::scope(&view.endpoints[view.selected_endpoint]),
        pane_id: "w0:p1".into(),
    });
    let delivered = view.update(cx, |view, cx| {
        view.deliver_notes(Some(target.clone()), "Picked: B\n".into(), None, None, cx)
    });
    assert_eq!(delivered, Delivered::Agent);
    view.update(cx, |view, cx| view.poll_deliveries(cx));
    view.read_with(cx, |view, cx| {
        // Held, not pasted into a pane Herdr would drop it for, and the
        // pane is asked into view.
        assert_eq!(view.deliveries.len(), 1);
        assert_eq!(
            view.deliveries
                .reveal
                .as_ref()
                .map(|reveal| reveal.pane_id()),
            Some("w0:p1")
        );
        assert!(!cx.try_global::<Feedback>().is_some_and(|f| f.has(&target)));
    });

    // The client views the agent's tab: the paste goes out. This fixture
    // has no connection, so it fails and the notes are kept.
    set_snapshot(&view, cx, snapshot("t1", Some("t1"), false));
    view.update(cx, |view, cx| view.poll_deliveries(cx));
    view.read_with(cx, |view, cx| {
        assert_eq!(view.deliveries.len(), 0);
        assert!(cx.global::<Feedback>().has(&target));
    });
}

/// Agents in `w0:p1` (tab `t1`) and `w0:p2` (tab `t2`), the client
/// viewing `focused`.
fn two_hidden(focused: &str) -> ClientShellSnapshot {
    let mut shown = serde_json::to_value(snapshot("t1", Some(focused), false)).unwrap();
    let mut pane = shown["panes"][1].clone();
    pane["pane_id"] = serde_json::json!("w0:p2");
    pane["tab_id"] = serde_json::json!("t2");
    shown["panes"].as_array_mut().unwrap().push(pane);
    let mut agent = shown["agents"][0].clone();
    agent["pane_id"] = serde_json::json!("w0:p2");
    agent["tab_id"] = serde_json::json!("t2");
    shown["agents"].as_array_mut().unwrap().push(agent);
    serde_json::from_value(shown).unwrap()
}

fn revealing(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, _| {
        view.deliveries
            .reveal
            .as_ref()
            .map(|reveal| reveal.pane_id().to_owned())
    })
}

/// Agents in two hidden tabs each get their notes: their panes come into
/// view one after the other, rather than the second reveal replacing the
/// first and leaving its notes to time out.
#[gpui::test]
fn hidden_agents_are_brought_into_view_in_turn(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    set_snapshot(&view, cx, two_hidden("t0"));
    view.update(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[view.selected_endpoint]);
        for pane in ["w0:p1", "w0:p2"] {
            let target = FeedbackKey {
                scope: scope.clone(),
                pane_id: pane.into(),
            };
            let delivered = view.deliver_notes(Some(target), format!("for {pane}"), None, None, cx);
            assert_eq!(delivered, Delivered::Agent);
        }
        view.poll_deliveries(cx);
    });
    assert_eq!(revealing(&view, cx).as_deref(), Some("w0:p1"));
    view.read_with(cx, |view, _| assert_eq!(view.deliveries.len(), 2));

    // The first is in view and pasted; the second's turn comes after.
    view.update(cx, |view, _| view.deliveries.reveal = None);
    set_snapshot(&view, cx, two_hidden("t1"));
    view.update(cx, |view, cx| view.poll_deliveries(cx));
    view.read_with(cx, |view, _| assert_eq!(view.deliveries.len(), 1));
    view.update(cx, |view, cx| view.poll_deliveries(cx));
    assert_eq!(revealing(&view, cx).as_deref(), Some("w0:p2"));

    set_snapshot(&view, cx, two_hidden("t2"));
    view.update(cx, |view, cx| view.poll_deliveries(cx));
    view.read_with(cx, |view, _| assert_eq!(view.deliveries.len(), 0));
}
