//! A pull request's number finds the space that holds it, whichever backend
//! keeps the space.

use super::*;
use crate::{browser::Location, core_terminals::panes::Panes, pull_request};
use sheprd_backend::TerminalId;
use sheprd_vcs::git::Identity;
use std::{path::Path, time::Instant};

// Pull requests are only looked up for an absolute checkout.
const FOLDER: &str = if cfg!(windows) {
    r"C:\src\site"
} else {
    "/src/site"
};
const KEY: &str = if cfg!(windows) {
    r"C:\src\app\.git"
} else {
    "/src/app/.git"
};

#[gpui::test]
fn a_number_finds_a_herdr_2_space_by_its_pull_request(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.menu.github = crate::github::Auth::connected_fixture();
            view.live.local_daemon_peer = true;
            view.core_terminals.seed_checkout_for_test(
                FOLDER,
                Some(Identity {
                    branch: Some("feature".into()),
                    key: KEY.into(),
                    label: "app".into(),
                    linked: true,
                    root: String::new(),
                }),
            );
            let terminal = TerminalId::new("t1").unwrap();
            let location = Location::core_terminal(Panes::single(terminal.clone()), false);
            let id = view
                .open_kept_workspace(None, Path::new(FOLDER), location, window, cx)
                .unwrap();
            let tab = view.core_terminals.tab_of(&terminal).unwrap();
            let scope = crate::browser::scope(&view.endpoints[0]);
            view.core_terminals.place_for_test(tab, scope, &id);
            view.refresh_core_session(cx);
            view.sync_pr_scope();
            view.open_palette(Filter::All, window, cx);
            // A lookup that finishes under an open palette is found too.
            let input = pull_request::key_input(KEY, Some("feature")).unwrap();
            view.menu
                .pr_cache
                .seed(input, pull_request::fixture().unwrap(), Instant::now());
            view.refresh_palette(window, cx);
            for query in ["8", "#8", "PR 8", "context menus"] {
                view.filter_palette(query, cx);
                let palette = view.menu.palette.as_ref().unwrap();
                let entry = palette.selected_entry().unwrap();
                assert!(
                    matches!(
                        &entry.action,
                        Action::Go { target: NavigationTarget::Workspace(found), .. }
                            if *found == id
                    ),
                    "{query}: {}",
                    entry.label
                );
                assert_eq!(entry.deck.pr.as_ref().unwrap().label, "#8");
            }
        })
    });
}
