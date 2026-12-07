use super::*;
use serde_json::json;

fn tabs() -> SavedTabs {
    SavedTabs::parse(
        &serde_json::to_vec(&json!({
            "tabs": [
                {"id": 1, "scope": "s", "workspace_id": "w", "title": "build",
                 "location": {"kind": "core_terminal", "panes": "t1"}},
                {"id": 2, "scope": "s", "workspace_id": "w", "title": " ",
                 "location": {"kind": "core_terminal", "panes": "t2"}},
                {"id": 3, "scope": "other", "workspace_id": "w", "title": "x",
                 "location": {"kind": "core_terminal", "panes": "t3"}}
            ],
            "workspaces": [
                {"id": "w", "scope": "s", "label": "api", "cwd": "/code/api", "custom": true}
            ]
        }))
        .unwrap(),
    )
    .unwrap()
}

fn id(terminal: &str) -> TerminalId {
    TerminalId::new(terminal).unwrap()
}

#[test]
fn an_agent_is_placed_by_its_tab_and_workspace() {
    let tabs = tabs();
    let mutes = Mutes::default();
    let view = View {
        scope: Some("s"),
        tabs: Some(&tabs),
        mutes: &mutes,
    };
    assert_eq!(view.place(&id("t1")).as_deref(), Some("api · build"));
    assert_eq!(view.place(&id("t2")).as_deref(), Some("api"));
    // Another daemon's tab, or a terminal the app shows nowhere.
    assert!(view.tab(&id("t3")).is_none());
    assert!(view.tab(&id("t9")).is_none());
}

#[test]
fn a_muted_device_tab_or_workspace_keeps_its_agents_quiet() {
    let tabs = tabs();
    let view = |mutes: &str| {
        let mutes = Mutes::parse(mutes.as_bytes());
        View {
            scope: Some("s"),
            tabs: Some(&tabs),
            mutes: &mutes,
        }
        .silenced(&id("t1"))
    };
    assert!(!view("{}"));
    assert!(view(r#"{"hosts":["local"]}"#));
    assert!(!view(r#"{"hosts":["build-box"]}"#));
    assert!(view(
        r#"{"kept":[{"scope":"s","kind":"tab","id":"1","muted_at":1}]}"#
    ));
    assert!(!view(
        r#"{"kept":[{"scope":"s","kind":"tab","id":"2","muted_at":1}]}"#
    ));
    assert!(view(
        r#"{"kept":[{"scope":"s","kind":"workspace","id":"w","muted_at":1}]}"#
    ));
}

#[test]
fn a_file_is_read_again_once_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mutes.json");
    let read = path.clone();
    let mut watched = Watched::new(vec![path.clone()], move || Mutes::load(&read));
    assert!(!watched.current().host("local"));
    std::fs::write(&path, r#"{"hosts":["local"]}"#).unwrap();
    assert!(watched.current().host("local"));
}
