//! The switcher lists only the built-in layouts `window_layouts` offers.
use super::*;

fn offering(ids: &[&str]) -> Data {
    let mut host = layouts_host(true, false);
    if let Data::Map(map) = &mut host {
        let ids = ids.iter().map(|id| (*id).into()).collect();
        map.insert("window_layouts".into(), Data::List(ids));
    }
    host
}

fn send(workspace: &mut Workspace, message: Data) {
    workspace.send("shell", "shell", message);
    workspace.flush();
}

fn shell_view(workspace: &Workspace) -> &Node {
    let shell = workspace.shell();
    assert!(shell.error().is_none(), "{:?}", shell.error());
    shell.view().unwrap_or_else(|| panic!("missing shell view"))
}

fn shell_texts(workspace: &Workspace) -> Vec<&str> {
    let mut found = Vec::new();
    texts(shell_view(workspace), &mut found);
    found
}

fn shell_mounts(workspace: &Workspace) -> Vec<&str> {
    let mut found = Vec::new();
    mounts(shell_view(workspace), &mut found);
    found
}

#[test]
fn the_switcher_offers_only_the_configured_layouts() {
    let (mut workspace, _fixture) = open_test_workspace();
    workspace.set_host("sheprd", offering(&["classic", "settled_stream"]));
    send(
        &mut workspace,
        Data::map([("toggle_layout_menu", true.into())]),
    );
    let shown = shell_texts(&workspace);
    assert!(shown.contains(&"Classic") && shown.contains(&"Agent View"));
    for hidden in ["Three-Pane", "War Room", "Swarm Radar"] {
        assert!(!shown.contains(&hidden), "{hidden} in {shown:?}");
    }
    // A window starts in Classic until another layout is picked.
    assert!(!shell_mounts(&workspace).contains(&"settled_agents"));

    // Customize and the layout creator keep to the same layouts.
    send(
        &mut workspace,
        Data::map([("toggle_layout_customize", true.into())]),
    );
    let shown = shell_texts(&workspace);
    assert!(shown.contains(&"Agent View"));
    for hidden in ["Three-Pane", "War Room", "Top 3 only"] {
        assert!(!shown.contains(&hidden), "{hidden} in {shown:?}");
    }
    send(
        &mut workspace,
        Data::map([("open_new_layout", true.into())]),
    );
    let shown = shell_texts(&workspace);
    assert!(shown.contains(&"Settled") && shown.contains(&"Worktrees"));
    for hidden in ["3-Pane", "War Room", "Pipeline", "Radar"] {
        assert!(!shown.contains(&hidden), "{hidden} in {shown:?}");
    }
}

#[test]
fn a_layout_no_longer_offered_gives_way_to_classic_and_returns_live() {
    let (mut workspace, _fixture) = open_test_workspace();
    workspace.set_host("sheprd", offering(&["classic", "war_room"]));
    send(
        &mut workspace,
        Data::map([("set_window_layout", "war_room".into())]),
    );
    assert!(shell_mounts(&workspace).contains(&"war_room"));

    workspace.set_host("sheprd", offering(&["classic", "settled_stream"]));
    workspace.flush();
    let mounted = shell_mounts(&workspace);
    assert!(!mounted.contains(&"war_room") && mounted.contains(&"worktrees"));

    workspace.set_host("sheprd", offering(&["classic", "war_room"]));
    workspace.flush();
    assert!(shell_mounts(&workspace).contains(&"war_room"));
}

#[test]
fn customize_keeps_one_offered_layout_on() {
    let (mut workspace, _fixture) = open_test_workspace();
    let ids = ["classic", "settled_stream"];
    workspace.set_host("sheprd", offering(&ids));
    let toggle = |id: &str| {
        Data::map([
            ("toggle_enabled_layout", id.into()),
            (
                "offered",
                Data::List(ids.iter().map(|id| (*id).into()).collect()),
            ),
        ])
    };
    // Turning Classic off moves the window to the other offered layout.
    send(&mut workspace, toggle("classic"));
    assert!(shell_mounts(&workspace).contains(&"settled_agents"));
    // The last one stays on.
    send(&mut workspace, toggle("settled_stream"));
    assert!(shell_mounts(&workspace).contains(&"settled_agents"));
}
