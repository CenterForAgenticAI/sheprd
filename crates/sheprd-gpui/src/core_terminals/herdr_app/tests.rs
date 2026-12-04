use super::*;
use serde_json::json;

fn spaces() -> Spaces {
    Spaces::read(json!({"spaces": [
        {"id": "web", "folder": "/src/web", "name": "", "tabs": [
            {"id": "a", "name": "server", "root": {"type": "row", "children": [
                {"type": "block", "content": {"terminal": "t1"}},
                {"type": "block", "content": {"terminal": "t2"}},
            ]}},
            {"id": "b", "name": "", "root": {"type": "block", "content": {"terminal": "t1"}}},
            {"id": "c", "name": "", "root": {"type": "block", "content": {"terminal": "gone"}}},
        ]},
        {"id": "notes", "folder": "/src/notes", "name": "Notes", "tabs": [
            {"id": "d", "name": "", "root": {"type": "block", "content": {"terminal": "t3"}}},
        ]},
        {"id": "mac/web", "folder": "/src/web", "name": "", "tabs": [
            {"id": "e", "name": "", "root": {"type": "block", "content": {"terminal": "t4"}}},
        ]},
    ]}))
    .unwrap()
}

fn live() -> HashSet<String> {
    ["t1", "t2", "t3", "t4"].map(str::to_owned).into()
}

#[test]
fn this_computers_spaces_list_live_terminals_no_tab_of_the_app_holds() {
    let held: HashSet<TerminalId> = [TerminalId::new("t3").unwrap()].into();
    let HerdrSpaces {
        spaces: projected,
        listed,
    } = project(&spaces(), &live(), &held);
    // Every tab of this computer's is listed, shown or not.
    let expected: std::collections::BTreeSet<String> = ["web", "a", "b", "c", "notes", "d"]
        .map(herdr_app_id)
        .into();
    assert_eq!(listed, expected);
    let ids: Vec<&str> = projected.iter().map(|space| space.id.as_str()).collect();
    assert_eq!(ids, [herdr_app_id("web"), herdr_app_id("notes")]);
    let web = &projected[0];
    assert_eq!((web.label.as_str(), web.custom), ("web", false));
    assert_eq!(web.cwd, "/src/web");
    // t1 shows once, in the first tab holding it; a finished terminal and
    // one the app's tab holds leave their tabs out.
    assert_eq!(web.tabs.len(), 1);
    assert_eq!(web.tabs[0].id, herdr_app_id("a"));
    assert_eq!(web.tabs[0].name.as_deref(), Some("server"));
    assert_eq!(web.tabs[0].panes.count(), 2);
    let notes = &projected[1];
    assert_eq!((notes.label.as_str(), notes.custom), ("Notes", true));
    assert!(notes.tabs.is_empty(), "the space stays, as on the phone");
}
