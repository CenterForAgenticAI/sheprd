//! The switcher lists only the built-in layouts `window_layouts` offers.
use super::*;

fn offer(workspace: &mut Workspace, ids: &[&str]) {
    workspace.set_host("sheprd", layouts_host(true, false));
    let ids = ids.iter().map(|id| (*id).into()).collect();
    workspace.set_host(
        "sheprd_offered_layouts",
        Data::map([("ids", Data::List(ids))]),
    );
    workspace.flush();
}

/// Whether the shell last told the native sidebar to group as Three-Pane does.
fn told_three_pane(workspace: &mut Workspace) -> Option<bool> {
    workspace
        .take_outbox()
        .iter()
        .filter(|(provider, _, _)| provider == "sheprd")
        .filter_map(|(_, _, body)| body.get("three_pane").and_then(Data::as_bool))
        .next_back()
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
    offer(&mut workspace, &["classic", "settled_stream"]);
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
    offer(&mut workspace, &["classic", "war_room"]);
    send(
        &mut workspace,
        Data::map([("set_window_layout", "war_room".into())]),
    );
    assert!(shell_mounts(&workspace).contains(&"war_room"));

    offer(&mut workspace, &["classic", "settled_stream"]);
    let mounted = shell_mounts(&workspace);
    assert!(!mounted.contains(&"war_room") && mounted.contains(&"worktrees"));

    offer(&mut workspace, &["classic", "war_room"]);
    assert!(shell_mounts(&workspace).contains(&"war_room"));
}

#[test]
fn classic_drops_three_pane_grouping_when_that_layout_is_no_longer_offered() {
    let (mut workspace, _fixture) = open_test_workspace();
    offer(&mut workspace, &["classic", "three_pane"]);
    send(
        &mut workspace,
        Data::map([("set_window_layout", "three_pane".into())]),
    );
    assert_eq!(told_three_pane(&mut workspace), Some(true));
    offer(&mut workspace, &["classic", "settled_stream"]);
    assert_eq!(told_three_pane(&mut workspace), Some(false));
    offer(&mut workspace, &["classic", "three_pane"]);
    assert_eq!(told_three_pane(&mut workspace), Some(true));
}

fn toggle(id: &str) -> Data {
    Data::map([("toggle_enabled_layout", id.into())])
}

#[test]
fn customize_keeps_one_offered_layout_on() {
    let (mut workspace, _fixture) = open_test_workspace();
    offer(&mut workspace, &["classic", "settled_stream"]);
    // Turning Classic off moves the window to the other offered layout.
    send(&mut workspace, toggle("classic"));
    assert!(shell_mounts(&workspace).contains(&"settled_agents"));
    // The last one stays on.
    send(&mut workspace, toggle("settled_stream"));
    assert!(shell_mounts(&workspace).contains(&"settled_agents"));
}

/// A layout of the user's own, on unless turned off, counts as one left.
#[test]
fn customize_can_leave_only_a_saved_custom_layout_on() {
    let (mut workspace, _fixture) = open_test_workspace();
    offer(&mut workspace, &["classic", "settled_stream"]);
    workspace.set_host("sheprd_layouts", custom_layout_host_data(0.0, None));
    workspace.flush();
    send(&mut workspace, toggle("classic"));
    send(&mut workspace, toggle("settled_stream"));
    assert!(shell_texts(&workspace).contains(&"Deep Review"));
    assert!(shell_mounts(&workspace).contains(&"pipeline"));
    // Now it is the last, so it stays.
    send(&mut workspace, toggle("custom:deep-review"));
    assert!(shell_mounts(&workspace).contains(&"pipeline"));
}

/// The creator saves no panel it does not show as picked.
#[test]
fn the_creator_starts_without_a_panel_that_is_not_offered() {
    let (mut workspace, _fixture) = open_test_workspace();
    offer(&mut workspace, &["classic"]);
    send(
        &mut workspace,
        Data::map([("open_new_layout", true.into())]),
    );
    send(
        &mut workspace,
        Data::map([("set_draft_name", true.into()), ("value", "Plain".into())]),
    );
    send(
        &mut workspace,
        Data::map([("submit_new_layout", true.into())]),
    );
    let sent = workspace.take_outbox();
    let created = sent
        .iter()
        .find(|(provider, _, _)| provider == "sheprd_layouts")
        .and_then(|(_, _, body)| body.get("create"))
        .unwrap_or_else(|| panic!("no layout created: {sent:?}"));
    assert_eq!(created.get("left_mod").and_then(Data::as_str), Some("none"));
}
