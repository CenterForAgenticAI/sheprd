#![allow(clippy::unwrap_used)]
use super::*;

mod closed_project_prune;
mod closed_projects;
mod core_terminals;
mod editors;
mod herdr_app;
mod kept;
mod move_workspace;
mod orchestrator_tabs;
mod ownership;
mod px0;
mod spaces;

fn url(value: &str) -> Option<Location> {
    Some(Location::Web {
        url: WebUrl::try_from(value).unwrap(),
    })
}

#[test]
fn tabs_belong_to_one_workspace_of_one_daemon() {
    let mut store = Store::default();
    let local = Scope::local("/tmp/herdr-client.sock".as_ref());
    let remote = Scope::endpoint("ssh:box");
    let a = store
        .open(local.clone(), "w_1", url("http://localhost:3000"), None)
        .unwrap();
    let b = store
        .open(remote.clone(), "w_1", url("https://example.com/"), None)
        .unwrap();
    assert_ne!(a, b);
    let ids = |scope, workspace| {
        store
            .in_workspace(scope, workspace)
            .map(|tab| tab.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&local, "w_1"), [a]);
    assert_eq!(ids(&remote, "w_1"), [b]);
    assert!(ids(&local, "w_2").is_empty());
    assert_eq!(store.get(a).unwrap().title, "localhost");
    let blank = store.open(local, "w_1", None, None).unwrap();
    assert_eq!(store.get(blank).unwrap().title, "New Tab");
}

#[test]
fn a_moved_tab_lands_beside_another_of_its_workspace() {
    let mut store = Store::default();
    let scope = Scope::endpoint("local");
    let open =
        |store: &mut Store, workspace| store.open(scope.clone(), workspace, None, None).unwrap();
    let a = open(&mut store, "w_1");
    let other = open(&mut store, "w_2");
    let b = open(&mut store, "w_1");
    let c = open(&mut store, "w_1");
    let ids = |store: &Store| {
        store
            .in_workspace(&scope, "w_1")
            .map(|tab| tab.id)
            .collect::<Vec<_>>()
    };
    assert!(store.move_tab(c, Beside::Before(a)));
    assert_eq!(ids(&store), [c, a, b]);
    assert!(store.move_tab(c, Beside::After(b)));
    assert_eq!(ids(&store), [a, b, c]);
    // Where it already stands, beside itself, or beside a missing tab,
    // nothing moves.
    assert!(!store.move_tab(c, Beside::After(b)));
    assert!(!store.move_tab(b, Beside::Before(b)));
    assert!(!store.move_tab(b, Beside::Before(TabId::test(999))));
    assert_eq!(ids(&store), [a, b, c]);
    assert_eq!(
        store
            .in_workspace(&scope, "w_2")
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [other]
    );
}

#[test]
fn visits_update_address_and_a_clean_title() {
    let mut store = Store::default();
    let scope = Scope::endpoint("local");
    let id = store
        .open(scope, "w_1", url("https://a.test/"), None)
        .unwrap();
    assert!(store.visited(id, url("https://b.test/x"), Some(" Docs\u{7}\n ")));
    let tab = store.get(id).unwrap();
    assert_eq!(tab.location, url("https://b.test/x"));
    assert_eq!(tab.title, "Docs");
    assert!(!store.visited(id, None, Some("")));
    assert!(!store.visited(id, None, Some("Docs")));
    assert!(store.visited(id, None, Some("\u{202e}txt.exe")));
    assert_eq!(store.get(id).unwrap().title, "txt.exe");
    let long = "x".repeat(MAX_TITLE_CHARS * 2);
    assert!(store.visited(id, None, Some(&long)));
    assert_eq!(store.get(id).unwrap().title.len(), MAX_TITLE_CHARS);
}

#[test]
fn closing_a_workspace_only_touches_the_named_daemon() {
    let mut store = Store::default();
    let (one, two) = (Scope::endpoint("local"), Scope::endpoint("ssh:x"));
    let gone = store
        .open(one.clone(), "w_gone", url("https://a.test/"), None)
        .unwrap();
    let kept = store
        .open(one.clone(), "w_1", url("https://a.test/"), None)
        .unwrap();
    let other = store
        .open(two, "w_gone", url("https://a.test/"), None)
        .unwrap();
    let closed = ["w_gone".to_owned()];
    assert!(store.has_workspaces(&one, &closed));
    assert!(store.forget_workspaces(&one, &closed));
    assert!(!store.has_workspaces(&one, &closed));
    assert!(!store.forget_workspaces(&one, &closed));
    assert!(store.get(gone).is_none());
    assert!(store.get(kept).is_some() && store.get(other).is_some());
    assert!(store.close(kept).is_some());
    assert!(store.close(kept).is_none());
}

#[test]
fn saved_tabs_round_trip_and_invalid_files_are_rejected() {
    let mut store = Store::default();
    let id = store
        .open(
            Scope::endpoint("local"),
            "w_1",
            url("https://a.test/"),
            None,
        )
        .unwrap();
    let bytes = serde_json::to_vec(&Saved {
        more_tabs: Vec::new(),
        synced: Default::default(),
        mixed: Default::default(),
        tabs: store.tabs.clone(),
        workspaces: Vec::new(),
    })
    .unwrap();
    let restored = Store::with_tabs(parse(&bytes).unwrap().tabs, None);
    assert_eq!(restored.tabs, store.tabs);
    // New tabs never reuse a restored ID.
    assert!(restored.next > id.0);
    for invalid in [
        r#"{"tabs":[{"id":0,"scope":"local","workspace_id":"w","location":{"kind":"web","url":"file:///etc/passwd"},"title":""}]}"#,
        r#"{"tabs":[{"id":0,"scope":"local","workspace_id":"","location":{"kind":"web","url":"https://a.test/"},"title":""}]}"#,
        r#"{"tabs":[{"id":0,"scope":"local","workspace_id":"w","location":null,"title":"","origin":""}]}"#,
        r#"{"tabs":"#,
    ] {
        assert!(parse(invalid.as_bytes()).is_err(), "{invalid}");
    }
}

#[test]
fn an_agent_reopening_its_page_reuses_the_tab() {
    let mut store = Store::default();
    let scope = Scope::endpoint("local");
    let page = url("https://a.test/");
    let mine = store
        .open(scope.clone(), "w_1", page.clone(), Some("w_1:p1".into()))
        .unwrap();
    let theirs = store
        .open(scope.clone(), "w_1", page.clone(), Some("w_1:p2".into()))
        .unwrap();
    let page = page.unwrap();
    assert_eq!(
        store.opened_before(&scope, "w_1", Some("w_1:p1"), &page),
        Some(mine)
    );
    assert_eq!(
        store.opened_before(&scope, "w_1", Some("w_1:p2"), &page),
        Some(theirs)
    );
    assert_eq!(store.opened_before(&scope, "w_1", None, &page), None);
    assert_eq!(
        store.opened_before(&scope, "w_2", Some("w_1:p1"), &page),
        None
    );
    let ids: Vec<_> = store.opened_by("w_1:p1").map(|tab| tab.id).collect();
    assert_eq!(ids, [mine]);
}

#[test]
fn opening_a_signed_in_page_again_reuses_its_tab() {
    let mut store = Store::default();
    let scope = Scope::endpoint("local");
    let address = WebUrl::signing_in("http://127.0.0.1:4100/", "token=secret");
    let page = url(&address);
    let tab = store
        .open(scope.clone(), "w_1", page.clone(), Some("w_1:p1".into()))
        .unwrap();
    // Its page loaded, and the address lost the sign-in.
    let loaded = page.as_ref().unwrap().visited(&address);
    assert_eq!(loaded, url("http://127.0.0.1:4100/"));
    assert!(store.visited(tab, loaded, None));
    assert_eq!(
        store.opened_before(&scope, "w_1", Some("w_1:p1"), &page.unwrap()),
        Some(tab)
    );
    let other = url("http://127.0.0.1:4101/").unwrap();
    assert_eq!(
        store.opened_before(&scope, "w_1", Some("w_1:p1"), &other),
        None
    );
}

/// A workspace's VS Code tab is listed in its strips like any tab, and is
/// still its one VS Code tab, never handed to an agent.
#[test]
fn a_workspace_has_one_vs_code_tab_listed_in_its_strips() {
    let mut store = Store::default();
    let (local, remote) = (Scope::endpoint("local"), Scope::endpoint("ssh:box"));
    let page = url("http://127.0.0.1:8000/");
    let strip = store.open(local.clone(), "w_1", None, None).unwrap();
    assert!(store.code_tab(&local, "w_1").is_none());
    let code = store
        .open_editor_tab(local.clone(), "w_1", Editor::VsCode, page.clone())
        .unwrap();
    assert_ne!(code, strip);
    // Opening it again finds the same tab, wherever it went since.
    store.visited(code, url("http://127.0.0.1:8000/?folder=/x"), None);
    assert_eq!(
        store.open_editor_tab(local.clone(), "w_1", Editor::VsCode, page.clone()),
        Some(code)
    );
    assert_eq!(
        store.get(code).unwrap().location,
        url("http://127.0.0.1:8000/?folder=/x")
    );
    // One opened before its server's address is known gets it later.
    let waiting = store
        .open_editor_tab(local.clone(), "w_2", Editor::VsCode, None)
        .unwrap();
    assert_eq!(store.get(waiting).unwrap().location, None);
    // Each workspace of each daemon has its own.
    let other = store
        .open_editor_tab(remote.clone(), "w_1", Editor::VsCode, page.clone())
        .unwrap();
    assert_ne!(other, code);
    assert_eq!(store.code_tab(&local, "w_1").map(|tab| tab.id), Some(code));
    // The strips list it with the workspace's other tabs.
    let listed: Vec<_> = store
        .in_workspace(&local, "w_1")
        .map(|tab| tab.id)
        .collect();
    assert_eq!(listed, [strip, code]);
    // An agent showing the same page gets a tab of its own.
    let page = page.unwrap();
    assert_eq!(store.opened_before(&local, "w_1", None, &page), None);
    // It goes with its workspace.
    assert!(store.forget_workspaces(&local, &["w_1".to_owned()]));
    assert!(store.code_tab(&local, "w_1").is_none());
    assert!(store.code_tab(&remote, "w_1").is_some());
}

/// Development builds saved the tab as in a side panel (`code`) or moved
/// to the groups (`code_group`); both restore as the VS Code tab.
#[test]
fn saved_vs_code_tabs_round_trip_and_older_places_still_read() {
    let mut store = Store::default();
    let scope = Scope::endpoint("local");
    store
        .open(scope.clone(), "w_1", url("https://a.test/"), None)
        .unwrap();
    store
        .open_editor_tab(
            scope.clone(),
            "w_1",
            Editor::VsCode,
            url("http://127.0.0.1:8000/"),
        )
        .unwrap();
    let bytes = serde_json::to_vec(&Saved {
        more_tabs: Vec::new(),
        synced: Default::default(),
        mixed: Default::default(),
        tabs: store.tabs.clone(),
        workspaces: Vec::new(),
    })
    .unwrap();
    let restored = Store::with_tabs(parse(&bytes).unwrap().tabs, None);
    assert_eq!(restored.tabs, store.tabs);
    assert!(restored.code_tab(&scope, "w_1").is_some());
    let old =
        r#"{"tabs":[{"id":0,"scope":"local","workspace_id":"w","location":null,"title":""}]}"#;
    let tabs = parse(old.as_bytes()).unwrap().tabs;
    assert_eq!(tabs[0].place, Place::Group);
    for place in ["code", "code_group"] {
        let saved = format!(
            r#"{{"tabs":[{{"id":0,"scope":"local","workspace_id":"w","location":null,"title":"","place":"{place}"}}]}}"#
        );
        assert_eq!(
            parse(saved.as_bytes()).unwrap().tabs[0].place,
            Place::Editor(Editor::VsCode)
        );
    }
    for invalid in [
        r#"{"tabs":[{"id":0,"scope":"local","workspace_id":"w","location":null,"title":"","origin":"w:p1","place":"code"}]}"#,
        r#"{"tabs":[{"id":0,"scope":"local","workspace_id":"w","location":null,"title":"","place":"sidebar"}]}"#,
    ] {
        assert!(parse(invalid.as_bytes()).is_err(), "{invalid}");
    }
}

#[test]
fn the_store_is_bounded() {
    let mut store = Store::default();
    let (busy, other) = (Scope::endpoint("busy"), Scope::endpoint("other"));
    let open = |store: &mut Store, scope: &Scope| {
        store.open(scope.clone(), "w", url("https://a.test/"), None)
    };
    for _ in 0..MAX_HOST_TABS {
        assert!(open(&mut store, &busy).is_some());
    }
    assert!(open(&mut store, &busy).is_none());
    let full = TabsFull::Host {
        open: MAX_HOST_TABS,
    };
    assert_eq!(store.tabs_full(&busy), Some(full));
    // One busy host never takes another's room.
    let first = open(&mut store, &other).unwrap();

    store.fill_for_test(0);
    assert!(open(&mut store, &other).is_none());
    assert_eq!(
        store.tabs_full(&other),
        Some(TabsFull::All { open: MAX_TABS })
    );
    store.close(first);
    assert!(open(&mut store, &other).is_some());
}

/// Versions that kept 256 tabs refuse a longer `tabs` and start empty, so
/// the others are saved apart, and every reader of this version joins them.
#[test]
fn tabs_past_the_first_are_saved_where_older_versions_pass_over_them() {
    let mut store = Store::default();
    let all = store.fill_for_test(MAX_TABS - 300);
    assert_eq!(all.len(), 300);
    let bytes = serde_json::to_vec(&store.saved()).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["tabs"].as_array().unwrap().len(), 256);
    assert_eq!(file["more_tabs"].as_array().unwrap().len(), 44);
    let read: Vec<TabId> = (parse(&bytes).unwrap().tabs.iter())
        .map(|tab| tab.id)
        .collect();
    assert_eq!(read, all);
    assert!(sheprd_session::SavedTabs::parse(&bytes).is_ok());
}

#[test]
fn a_file_with_too_many_tabs_keeps_the_first_ones() {
    let mut store = Store::default();
    store.fill_for_test(0);
    let mut saved = store.saved();
    saved.more_tabs.push(saved.tabs[0].clone());
    let bytes = serde_json::to_vec(&saved).unwrap();
    assert_eq!(parse(&bytes).unwrap().tabs.len(), MAX_TABS);
}

/// A title differs only once cleaned as [`Store::visited`] cleans it, so a
/// raw one with spaces or control characters is not a change every tick.
#[test]
fn retitles_compares_the_cleaned_title() {
    let mut store = Store::default();
    let id = store
        .open(
            Scope::endpoint("local"),
            "w_1",
            url("https://a.test/"),
            None,
        )
        .unwrap();
    assert!(store.visited(id, None, Some("Docs")));
    assert!(!store.retitles(id, " Docs\u{7}\n "));
    assert!(!store.retitles(id, ""));
    assert!(store.retitles(id, "Other"));
}

/// A shared document can take a host past its limit; closing tabs there
/// make no room until it is back under.
#[test]
fn closing_tabs_make_no_room_on_a_host_still_past_its_limit() {
    let mut store = Store::default();
    let host = Scope::endpoint("crowded");
    store.crowd_for_test(&host, MAX_HOST_TABS + 1);
    let room = store.room(&host);
    assert!(!room.host_fits(1, 1));
    assert!(room.host_fits(1, 2));
    assert!(
        room.host_fits(0, 0),
        "a move that opens none there still goes"
    );
    assert!(room.all_fit(1, 0));
}
