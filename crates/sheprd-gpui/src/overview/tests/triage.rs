//! Regression tests for M1 Overview triage invariants: inline draft ownership,
//! grouped range selection & keyboard order, and search selection pruning.

use super::page::{bounds, click, draw, fixture, row, window};
use crate::{
    overview::{State, excerpt::Excerpt, selection::Pick},
    sidebar::ActivityPanel,
};
use gpui::{Modifiers, VisualTestContext};
use sheprd_client::{ConnectTarget, protocol::AgentStatus};
use std::sync::Arc;

fn command_click(cx: &mut VisualTestContext, selector: impl Into<String>) {
    let selector = selector.into();
    let area = bounds(cx, selector.clone()).unwrap_or_else(|| panic!("{selector}"));
    let modifiers = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(area.center(), modifiers);
    draw(cx);
}

#[gpui::test]
fn switching_inspected_row_clears_inline_drawer_draft(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    let working = row(&view, cx, State::Working);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.endpoints[0].connection.target = ConnectTarget::Local;
        });
    });

    click(cx, format!("overview-row-{blocked}"));
    cx.update(|_, cx| {
        let input = view.read(cx).overview.inline_reply.clone();
        input.update(cx, |field, cx| field.set_text_at("draft for A", 11, cx));
    });
    draw(cx);

    // Switching to another row clears A's draft so it can never be queued for B.
    click(cx, format!("overview-row-{working}"));
    assert_eq!(
        cx.update(|_, cx| view
            .read(cx)
            .overview
            .inline_reply
            .read(cx)
            .text()
            .to_owned()),
        ""
    );
    assert!(cx.update(|_, cx| view.read(cx).overview.replies.is_empty()));
}

#[gpui::test]
fn twin_blocked_agents_keep_inline_strip_editors_separate(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            // Two blocked agents sharing workspace and name, differing only by pane ID.
            let mut twin = snapshot.agents[0].clone();
            twin.pane_id = "p-twin".into();
            twin.agent_status = AgentStatus::Blocked;
            snapshot.agents.push(twin);
            view.live.snapshot = Some(Arc::new(snapshot));
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.poll_overview(cx);
            let endpoint = view.endpoints[0].id.clone();
            let first_pane = view.live.snapshot.as_ref().unwrap().agents[0]
                .pane_id
                .clone();
            view.overview.excerpts = vec![
                Excerpt {
                    endpoint: endpoint.clone(),
                    pane: first_pane,
                    lines: vec!["First prompt?".into()],
                },
                Excerpt {
                    endpoint,
                    pane: "p-twin".into(),
                    lines: vec!["Twin prompt?".into()],
                },
            ];
            cx.notify();
        });
    });
    draw(cx);

    let (first_pick, twin_pick) = cx.update(|_, cx| {
        let view = view.read(cx);
        let endpoint = view.endpoints[0].id.clone();
        let first_pane = view.live.snapshot.as_ref().unwrap().agents[0]
            .pane_id
            .clone();
        (
            Pick::Pane {
                endpoint: endpoint.clone(),
                pane: first_pane,
            },
            Pick::Pane {
                endpoint,
                pane: "p-twin".into(),
            },
        )
    });

    click(
        cx,
        format!("overview-inline-trigger-{}", first_pick.selector()),
    );
    assert!(
        bounds(
            cx,
            format!("overview-inline-send-{}", first_pick.selector())
        )
        .is_some()
    );
    assert!(bounds(cx, format!("overview-inline-send-{}", twin_pick.selector())).is_none());
    assert!(
        bounds(
            cx,
            format!("overview-inline-trigger-{}", twin_pick.selector())
        )
        .is_some()
    );
}

#[gpui::test]
fn repo_grouping_range_selection_and_arrows_follow_displayed_order(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    // A (blocked, repo X), B (done, repo Y), C (working, repo X).
    // Status order is A, B, C; Repo-grouped displayed order is A, C, B.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.workspaces[0].label = "repo-x".into();
            snapshot.workspaces[1].label = "repo-y".into();
            snapshot.workspaces[0].worktree = None;
            snapshot.workspaces[1].worktree = None;

            let a_ws = snapshot.workspaces[0].workspace_id.clone();
            let b_ws = snapshot.workspaces[1].workspace_id.clone();
            let mut a = snapshot.agents[0].clone();
            a.pane_id = "p-a".into();
            a.workspace_id = a_ws.clone();
            a.name = Some("agent-a".into());
            a.display_agent = None;
            a.agent_status = AgentStatus::Blocked;

            let mut b = a.clone();
            b.pane_id = "p-b".into();
            b.workspace_id = b_ws;
            b.name = Some("agent-b".into());
            b.agent_status = AgentStatus::Done;

            let mut c = a.clone();
            c.pane_id = "p-c".into();
            c.workspace_id = a_ws;
            c.name = Some("agent-c".into());
            c.agent_status = AgentStatus::Working;

            snapshot.agents = vec![a, b, c];
            view.live.snapshot = Some(Arc::new(snapshot));
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.poll_overview(cx);
        });
    });
    draw(cx);

    click(cx, "overview-group-repo");
    let a = row(&view, cx, State::Blocked);
    let b = row(&view, cx, State::Done);
    let c = row(&view, cx, State::Working);

    // Shift-clicking from A to C under Repo grouping must select only A and C, not B.
    command_click(cx, format!("overview-row-{a}"));
    let c_bounds = bounds(cx, format!("overview-row-{c}")).unwrap();
    cx.simulate_click(c_bounds.center(), Modifiers::shift());
    draw(cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        let endpoint = view.endpoints[0].id.clone();
        let pick = |pane: &str| Pick::Pane {
            endpoint: endpoint.clone(),
            pane: pane.into(),
        };
        assert!(view.overview.selection.contains(&pick("p-a")));
        assert!(view.overview.selection.contains(&pick("p-c")));
        assert!(
            !view.overview.selection.contains(&pick("p-b")),
            "B sits outside the displayed A..C range under Repo grouping"
        );
        assert_eq!(view.overview.selection.len(), 2);
    });

    // Arrow navigation follows the exact same displayed order: A -> C -> B.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.focus_activity_section(window, cx));
    });
    let inspected_key = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = view.read(cx);
            let sections = view.overview_page_sections(cx);
            view.inspected_row(&sections)
                .filter(|_| view.overview.inspector.is_open())
                .map(|(row, _)| row.key.selector())
        })
    };
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected_key(cx).as_deref(), Some(a.as_str()));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected_key(cx).as_deref(), Some(c.as_str()));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected_key(cx).as_deref(), Some(b.as_str()));
}

#[gpui::test]
fn search_prunes_hidden_rows_from_batch_selection(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    let done = row(&view, cx, State::Done);

    command_click(cx, format!("overview-row-{blocked}"));
    command_click(cx, format!("overview-row-{done}"));
    assert_eq!(cx.update(|_, cx| view.read(cx).overview.selection.len()), 2);

    // Narrow search to only the `finished` agent; the hidden blocked row must
    // leave the selection immediately so the batch bar never overstates count.
    cx.update(|_, cx| {
        let search = view.read(cx).overview.search.clone();
        search.update(cx, |input, cx| input.set_text_at("finished", 8, cx));
    });
    draw(cx);
    assert_eq!(cx.update(|_, cx| view.read(cx).overview.selection.len()), 1);
    assert!(cx.debug_bounds("overview-batch").is_some());

    // Narrowing to nothing hides the batch bar and empties selection.
    cx.update(|_, cx| {
        let search = view.read(cx).overview.search.clone();
        search.update(cx, |input, cx| input.set_text_at("zzz-none", 8, cx));
    });
    draw(cx);
    assert_eq!(cx.update(|_, cx| view.read(cx).overview.selection.len()), 0);
    assert!(cx.debug_bounds("overview-batch").is_none());
}

#[gpui::test]
fn board_range_selection_and_arrows_follow_board_card_order(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    // Three blocked agents: A(repo-x), B(repo-y), C(repo-x).
    // Repo grouping orders them A, C, B, while Board draws them A, B, C.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
            snapshot.workspaces[0].label = "repo-x".into();
            snapshot.workspaces[1].label = "repo-y".into();
            snapshot.workspaces[0].worktree = None;
            snapshot.workspaces[1].worktree = None;

            let a_ws = snapshot.workspaces[0].workspace_id.clone();
            let b_ws = snapshot.workspaces[1].workspace_id.clone();
            let mut a = snapshot.agents[0].clone();
            a.pane_id = "p-a".into();
            a.workspace_id = a_ws.clone();
            a.name = Some("agent-a".into());
            a.display_agent = None;
            a.agent_status = AgentStatus::Blocked;

            let mut b = a.clone();
            b.pane_id = "p-b".into();
            b.workspace_id = b_ws;
            b.name = Some("agent-b".into());

            let mut c = a.clone();
            c.pane_id = "p-c".into();
            c.workspace_id = a_ws;
            c.name = Some("agent-c".into());

            snapshot.agents = vec![a, b, c];
            view.live.snapshot = Some(Arc::new(snapshot));
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.poll_overview(cx);
        });
    });
    draw(cx);

    // Choose Repo grouping first, then switch to Board mode.
    click(cx, "overview-group-repo");
    click(cx, "overview-mode-board");

    let (a_key, b_key, c_key) = cx.update(|_, cx| {
        let rows = view.read(cx).overview_rows(cx);
        (
            rows[0].key.selector(),
            rows[1].key.selector(),
            rows[2].key.selector(),
        )
    });

    // Shift-clicking A then B on Board must select only A and B, never C.
    command_click(cx, format!("overview-card-{a_key}"));
    let b_bounds = bounds(cx, format!("overview-card-{b_key}")).unwrap();
    cx.simulate_click(b_bounds.center(), Modifiers::shift());
    draw(cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        let endpoint = view.endpoints[0].id.clone();
        let pick = |pane: &str| Pick::Pane {
            endpoint: endpoint.clone(),
            pane: pane.into(),
        };
        assert!(view.overview.selection.contains(&pick("p-a")));
        assert!(view.overview.selection.contains(&pick("p-b")));
        assert!(
            !view.overview.selection.contains(&pick("p-c")),
            "C sits outside A..B in Board card order"
        );
        assert_eq!(view.overview.selection.len(), 2);
    });

    // Arrow navigation in Board mode also steps A -> B -> C (not A -> C -> B).
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.focus_activity_section(window, cx));
    });
    let inspected_key = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = view.read(cx);
            let sections = view.overview_page_sections(cx);
            view.inspected_row(&sections)
                .filter(|_| view.overview.inspector.is_open())
                .map(|(row, _)| row.key.selector())
        })
    };
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected_key(cx).as_deref(), Some(a_key.as_str()));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected_key(cx).as_deref(), Some(b_key.as_str()));
    cx.simulate_keystrokes("down");
    draw(cx);
    assert_eq!(inspected_key(cx).as_deref(), Some(c_key.as_str()));
}
