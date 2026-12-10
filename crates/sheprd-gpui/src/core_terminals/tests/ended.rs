//! A tab whose last pane's program ended, as a shell left with Ctrl-D,
//! closes as Herdr 1's does; an archive script's stays on its output.

use super::{
    accessibility::look,
    commands::{id, window_with_split},
    worker::{Scripted, size, until},
};
use crate::{
    SheprdWindow,
    browser::{Store, TabId},
    core_terminals::{CoreTerminalView, worker},
    terminal_painter::TerminalPainter,
};
use gpui::{AppContext as _, Entity, VisualTestContext};
use sheprd_backend::{Exit, Role, RunState, SurfaceUpdate, TerminalInfo};
use sheprd_client::protocol::AgentStatus;
use std::{cell::RefCell, rc::Rc};

/// Gives `tab`'s pane `name` a program that ends, and polls the window's
/// panes until it has.
fn end(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, tab: TabId, name: &str) {
    let backend = Scripted::default();
    backend.push(vec![SurfaceUpdate::Ended(Exit { code: Some(0) })]);
    let pane = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let link = worker::spawn(backend, id(name), size(80, 24), Role::Active).unwrap();
            let painter = Rc::new(RefCell::new(TerminalPainter::default()));
            let pane =
                cx.new(|cx| CoreTerminalView::new(id(name), link, look(), painter, false, cx));
            view.core_terminals
                .views
                .insert((tab, id(name)), pane.clone());
            pane
        })
    });
    until(|| {
        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                pane.poll(window, cx);
                pane.ended().then_some(())
            })
        })
    });
    cx.update(|window, cx| view.update(cx, |view, cx| view.poll_core_panes(window, cx)));
}

fn is_open(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, tab: TabId) -> bool {
    cx.update(|_, cx| {
        view.read(cx).core_terminals.tabs.contains_key(&tab)
            && cx.global::<Store>().get(tab).is_some()
    })
}

#[gpui::test]
fn a_tab_closes_when_its_only_program_ends(cx: &mut gpui::TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["shell"]);
    end(&view, cx, tab, "shell");
    assert!(!is_open(&view, cx, tab), "the ended shell's tab must close");
}

#[gpui::test]
fn a_split_pane_that_ends_leaves_its_tab_open(cx: &mut gpui::TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["left", "right"]);
    end(&view, cx, tab, "left");
    assert!(is_open(&view, cx, tab));
    cx.update(|_, cx| {
        let shown = &view.read(cx).core_terminals.tabs[&tab];
        assert!(!shown.panes.contains(&id("left")));
        assert!(shown.panes.contains(&id("right")));
    });
}

#[gpui::test]
fn a_view_left_over_from_a_replaced_pane_never_closes_the_live_one(cx: &mut gpui::TestAppContext) {
    // Another window replaced pane "gone" with "live"; this window still
    // holds the old pane's view for a tick, and its program ended.
    let (view, cx, tab) = window_with_split(cx, &["live"]);
    end(&view, cx, tab, "gone");
    assert!(is_open(&view, cx, tab), "the live pane's tab must stay");
}

#[gpui::test]
fn an_ended_archive_script_stays_on_its_output(cx: &mut gpui::TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["archive"]);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.infos.insert(TerminalInfo {
                agent: AgentStatus::Unknown,
                cwd: None,
                foreground: None,
                id: id("archive"),
                labels: [(
                    crate::worktree_scripts::ARCHIVE_LABEL.to_owned(),
                    "attempt".to_owned(),
                )]
                .into(),
                name: None,
                reporter: None,
                state: RunState::Running,
                title: None,
            });
            // Seen while it runs; herdr-core then stops listing the
            // finished terminal, its labels with it.
            view.poll_core_panes(window, cx);
            view.core_terminals.infos = Default::default();
        })
    });
    end(&view, cx, tab, "archive");
    assert!(
        is_open(&view, cx, tab),
        "a failed archive must stay readable"
    );
}
