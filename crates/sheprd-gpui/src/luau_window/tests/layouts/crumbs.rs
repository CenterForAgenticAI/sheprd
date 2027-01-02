//! The space and project named in the Agent View's header, and the one row
//! that header shares with the tabs.
use {
    super::{super::super::action, *},
    crate::sidebar::hosted::Action,
};

const HEADER: f32 = 34.;

fn space(id: &str, project: &str, label: &str, branch: &str, focused: bool) -> Data {
    Data::map([
        ("id", id.into()),
        ("endpoint", "local".into()),
        ("project_id", format!("repo:{project}").into()),
        ("project_name", project.into()),
        ("label", label.into()),
        ("branch", branch.into()),
        ("linked", true.into()),
        ("pr", "#440".into()),
        ("focused", focused.into()),
    ])
}

fn agent_view(spaces: Vec<Data>) -> (Workspace, tempfile::TempDir) {
    agent_view_with(spaces, Vec::new())
}

fn agent_view_with(spaces: Vec<Data>, devices: Vec<Data>) -> (Workspace, tempfile::TempDir) {
    let (mut workspace, fixture) = open_test_workspace();
    workspace.set_host(
        "sheprd",
        Data::map([
            ("moonframe_layouts", true.into()),
            ("section", false.into()),
            ("sidebar_visible", true.into()),
            ("agents_list", true.into()),
            ("workspaces", Data::List(spaces)),
            ("devices", Data::List(devices)),
            (
                "agents",
                Data::List(vec![Data::map([
                    ("pane", "p1".into()),
                    ("endpoint", "local".into()),
                    ("workspace", "w1".into()),
                    ("title", "Fix the rail".into()),
                    ("status", "blocked".into()),
                ])]),
            ),
        ]),
    );
    choose(&mut workspace, "settled_stream");
    (workspace, fixture)
}

fn choose(workspace: &mut Workspace, layout: &str) {
    send(workspace, "shell", "set_window_layout", layout.into());
}

fn send(workspace: &mut Workspace, slot: &str, key: &str, value: Data) {
    workspace.send(slot, slot, Data::map([(key, value)]));
    workspace.flush();
}

/// The crumbs' texts in a header `width` wide.
fn crumbs(workspace: &mut Workspace, width: f64) -> Vec<String> {
    workspace.send(
        "crumbs",
        "crumbs",
        Data::map([("measured", true.into()), ("width", width.into())]),
    );
    workspace.flush();
    shown(workspace)
}

fn shown(workspace: &Workspace) -> Vec<String> {
    let slot = workspace
        .slot("crumbs")
        .unwrap_or_else(|| panic!("missing crumbs slot"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let mut found = Vec::new();
    texts(
        slot.view().unwrap_or_else(|| panic!("missing crumbs view")),
        &mut found,
    );
    found.into_iter().map(str::to_owned).collect()
}

fn has(found: &[String], text: &str) -> bool {
    found.iter().any(|found| found == text)
}

/// Whether the header is drawn over the list's column, or as its own row.
fn header_floats(workspace: &Workspace) -> bool {
    fn find(node: &Node, floated: bool) -> Option<bool> {
        match node {
            Node::Mount(name) if name == "header" => Some(floated),
            Node::Stack(stack) => {
                let floated = floated || stack.frame.float.is_some();
                stack.children.iter().find_map(|child| find(child, floated))
            }
            _ => None,
        }
    }
    let shell = workspace.shell();
    assert!(shell.error().is_none(), "{:?}", shell.error());
    shell
        .view()
        .and_then(|view| find(view, false))
        .unwrap_or_else(|| panic!("missing header"))
}

fn mounted(workspace: &Workspace) -> Vec<&str> {
    let mut found = Vec::new();
    if let Some(view) = workspace.shell().view() {
        mounts(view, &mut found);
    }
    found
}

fn crumb_row(node: &Node) -> Option<&moonframe::moonframe_core::Stack> {
    let Node::Stack(stack) = node else {
        return None;
    };
    if let Some(Node::Stack(names)) = stack.children.first()
        && matches!(names.children.as_slice(), [Node::Mount(name)] if name == "crumbs")
    {
        return Some(stack);
    }
    stack.children.iter().find_map(crumb_row)
}

#[test]
fn the_agent_view_shares_one_row_while_its_list_shows() {
    let (mut workspace, _fixture) = agent_view(vec![space("w1", "sheprd", "rail", "rail", true)]);
    let sizes = |left: f64, full_header: bool| {
        Data::map([
            ("activity_bar", 48_f64.into()),
            ("build", 0_f64.into()),
            ("status_bar", 24_f64.into()),
            ("full_header", full_header.into()),
            ("header", f64::from(HEADER).into()),
            ("header_lead", 120_f64.into()),
            ("height", 780_f64.into()),
            ("left", left.into()),
            ("sizes", true.into()),
            ("width", 1500_f64.into()),
        ])
    };
    workspace.send(
        "shell",
        "shell",
        Data::map([("measured", "switcher".into()), ("width", 104_f64.into())]),
    );
    for (left, full_header, one_row) in [
        (392., false, true),
        (48., false, false),
        (392., true, false),
        (48., true, false),
    ] {
        workspace.send("shell", "shell", sizes(left, full_header));
        workspace.flush();
        // A header across the window is native, over a row of the crumbs' own.
        let header = mounted(&workspace).contains(&"header");
        assert_eq!(header, !full_header, "left {left}");
        if header {
            assert_eq!(header_floats(&workspace), one_row, "left {left}");
        }
        let crumbs = mounted(&workspace)
            .iter()
            .filter(|name| **name == "crumbs")
            .count();
        assert_eq!(crumbs, 1, "left {left}, full header {full_header}");
        let row = workspace
            .shell()
            .view()
            .and_then(crumb_row)
            .unwrap_or_else(|| panic!("missing breadcrumb row"));
        let frame = &row.frame;
        assert_eq!(frame.width, None, "the row spans the available width");
        let edges = frame.float.unwrap_or_else(|| panic!("missing insets"));
        let (start, end) = match (full_header, one_row) {
            (true, _) => (8., 8.),
            (false, true) => (120., 0.),
            (false, false) => (120., 110.),
        };
        assert_eq!((edges.left, edges.right), (Some(start), Some(end)));

        let Some(Node::Button(button)) = row.children.last() else {
            panic!("missing New worktree button");
        };
        assert_eq!(button.label, if one_row { "" } else { "New worktree" });
        assert_eq!(button.extras.tooltip.as_deref(), Some("New worktree"));
        assert_eq!(button.icon.as_ref().map(|icon| icon.name()), Some("plus"));
        let click = button
            .action
            .clone()
            .unwrap_or_else(|| panic!("missing click"));
        workspace.take_outbox();
        workspace.dispatch("shell", &click);
        assert!(workspace.take_outbox().iter().any(|(target, _, msg)| {
            target == "sheprd" && msg.get("command").and_then(Data::as_str) == Some("new_worktree")
        }));
    }
    workspace.send("shell", "shell", sizes(392., false));
    workspace.flush();
    choose(&mut workspace, "classic");
    assert!(!mounted(&workspace).contains(&"crumbs"));
}

#[test]
fn generated_names_lose_their_folder() {
    for (label, branch) in [
        ("worktree/misty-marsh-d3d6", "worktree/misty-marsh-d3d6"),
        ("worktree-misty-marsh-d3d6", "worktree/misty-marsh-d3d6"),
        // The project's own name says nothing its crumb does not.
        ("sheprd", "worktree/misty-marsh-d3d6"),
    ] {
        let (mut workspace, _fixture) =
            agent_view(vec![space("w1", "sheprd", label, branch, true)]);
        let found = crumbs(&mut workspace, 480.);
        for expected in ["sheprd", "misty-marsh-d3d6", "#440"] {
            assert!(has(&found, expected), "{label}: {expected} in {found:?}");
        }
    }
}

#[test]
fn wide_headers_show_both_names_in_full_after_resizing() {
    let project = "Desktop automation and agent controls";
    let name = "Give the agent full control of the workspace during a handoff";
    let (mut workspace, _fixture) = agent_view(vec![space("w1", project, name, name, true)]);
    for (width, full) in [(1200., true), (480., false), (1200., true)] {
        let found = crumbs(&mut workspace, width);
        for label in [project, name] {
            assert_eq!(has(&found, label), full, "{width}: {found:?}");
        }
        assert!(has(&found, "#440"), "{found:?}");
    }
}

#[test]
fn a_long_name_is_cut_in_its_middle_between_words() {
    for name in [
        "feature-agent-view-breadcrumb-navigation-for-desktop",
        "agent-view-breadcrumb-navigation-for-desktop-windows",
        "feat/acme-web-checkout-retry-refresh-and-then-some",
    ] {
        let (mut workspace, _fixture) = agent_view(vec![space("w1", "sheprd", name, name, true)]);
        for width in [340., 380., 420.] {
            let found = crumbs(&mut workspace, width);
            let shown = found
                .iter()
                .find(|text| text.contains('…'))
                .unwrap_or_else(|| panic!("a cut name in {found:?}"));
            let (head, tail) = shown.split_once('…').unwrap_or_default();
            assert!(name.starts_with(head) && name.ends_with(tail), "{shown}");
            let after = &name[head.len()..];
            let before = &name[..name.len() - tail.len()];
            assert!(
                after.starts_with(['-', '/']) && before.ends_with(['-', '/']),
                "{shown} cuts a word at {width}"
            );
        }
    }
}

#[test]
fn a_name_no_whole_words_fit_still_shows_both_ends() {
    for (name, width, head, tail) in [
        (
            "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzé",
            360.,
            "abcd",
            "yzé",
        ),
        (
            "feature-agent-view-breadcrumb-navigation-for-desktop",
            300.,
            "feat",
            "top",
        ),
    ] {
        let (mut workspace, _fixture) = agent_view(vec![space("w1", "sheprd", name, name, true)]);
        let found = crumbs(&mut workspace, width);
        assert!(
            found
                .iter()
                .any(|text| text.starts_with(head) && text.contains('…') && text.ends_with(tail)),
            "{found:?}"
        );
    }
}

#[test]
fn a_narrow_header_drops_the_pull_request_then_the_project() {
    let name = "agent-view-breadcrumbs";
    let (mut workspace, _fixture) = agent_view(vec![space("w1", "sheprd", name, name, true)]);
    let mut seen = Vec::new();
    for width in [480., 230., 150.] {
        let found = crumbs(&mut workspace, width);
        seen.push((has(&found, "sheprd"), has(&found, "#440")));
    }
    assert_eq!(seen, [(true, true), (true, false), (false, false)]);
    // The card then leads to the list the project's crumb would open.
    send(&mut workspace, "crumbs", "open", "space".into());
    assert!(has(&shown(&workspace), "Go to another space…"));
}

#[test]
fn the_card_and_the_list_say_where_you_are_and_can_go() {
    let (mut workspace, _fixture) = agent_view(vec![
        space("w1", "sheprd", "rail", "rail", true),
        space("w2", "sheprd", "tabs", "tabs", false),
        space("w3", "moonframe", "docs", "docs", false),
    ]);
    crumbs(&mut workspace, 480.);
    send(&mut workspace, "crumbs", "open", "space".into());
    let card = shown(&workspace);
    for expected in [
        "Pull request #440",
        "Changes",
        "1 agent",
        "Fix the rail",
        "Needs you",
    ] {
        assert!(has(&card, expected), "{expected} in {card:?}");
    }
    send(&mut workspace, "crumbs", "open", "project".into());
    let list = shown(&workspace);
    for expected in ["tabs", "Other projects", "docs", "New worktree in sheprd"] {
        assert!(has(&list, expected), "{expected} in {list:?}");
    }
    workspace.send(
        "crumbs",
        "crumbs",
        Data::map([("query", true.into()), ("value", "docs".into())]),
    );
    workspace.flush();
    let list = shown(&workspace);
    assert!(has(&list, "docs") && !has(&list, "tabs"), "{list:?}");
}

#[test]
fn the_list_finds_what_the_sidebar_folds_away() {
    let folded = |id: &str, repo: &str, label: &str| {
        Data::map([
            ("id", id.into()),
            ("endpoint", "ssh:studio".into()),
            ("label", label.into()),
            ("branch", label.into()),
            ("repo", repo.into()),
        ])
    };
    let (mut workspace, _fixture) = agent_view_with(
        vec![space("w1", "sheprd", "rail", "rail", true)],
        vec![Data::map([
            ("id", "ssh:studio".into()),
            ("label", "studio".into()),
            ("collapsed", true.into()),
            ("workspaces", Data::List(Vec::new())),
            (
                "search",
                Data::List(vec![
                    folded("w8", "sheprd", "hidden-rail"),
                    folded("w9", "moonframe", "hidden-docs"),
                ]),
            ),
        ])],
    );
    crumbs(&mut workspace, 480.);
    send(&mut workspace, "crumbs", "open", "project".into());
    let list = shown(&workspace);
    let at = |text: &str| list.iter().position(|found| found == text);
    // The same project's come first, though a device's rows name no id.
    assert!(
        at("hidden-rail").is_some() && at("hidden-rail") < at("Other projects"),
        "{list:?}"
    );
    assert!(at("Other projects") < at("hidden-docs"), "{list:?}");
}

#[test]
fn choosing_closes_what_is_open_and_asks_sheprd() {
    let (mut workspace, _fixture) = agent_view(vec![space("w1", "sheprd", "rail", "rail", true)]);
    crumbs(&mut workspace, 480.);
    for (message, expected) in [
        (Data::map([("new_chat", true.into())]), Action::NewChat),
        (
            Data::map([
                ("open_pull_request", "w1".into()),
                ("endpoint", "local".into()),
            ]),
            Action::OpenPullRequest {
                endpoint: Some("local".into()),
                workspace: "w1".into(),
            },
        ),
    ] {
        send(&mut workspace, "crumbs", "open", "space".into());
        assert!(has(&shown(&workspace), "Close space"));
        workspace.take_outbox();
        send(&mut workspace, "crumbs", "go", message);
        let asked = workspace
            .take_outbox()
            .into_iter()
            .filter_map(|(_, _, message)| action(&message))
            .collect::<Vec<_>>();
        assert_eq!(asked, [expected]);
        assert!(!has(&shown(&workspace), "Close space"));
    }
}
