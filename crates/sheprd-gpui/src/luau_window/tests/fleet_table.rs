use super::Data;
use moonframe::moonframe_core::{Node, Roots, Workspace};

fn texts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::Text(text) => found.push(&text.text),
        Node::Stack(stack) => {
            for child in &stack.children {
                texts(child, found);
            }
        }
        Node::Split(split) => {
            for pane in &split.panes {
                for child in &pane.children {
                    texts(child, found);
                }
            }
        }
        Node::Popover(popover) => {
            for child in &popover.anchor {
                texts(child, found);
            }
            texts(&popover.content, found);
        }
        Node::List(list) => {
            for row in &list.rows {
                texts(row, found);
            }
        }
        _ => {}
    }
}

fn has_list(node: &Node, id: &str) -> bool {
    match node {
        Node::List(list) => list.id == id,
        Node::Stack(stack) => stack.children.iter().any(|c| has_list(c, id)),
        Node::Split(split) => split
            .panes
            .iter()
            .flat_map(|p| &p.children)
            .any(|c| has_list(c, id)),
        _ => false,
    }
}

#[test]
fn fleet_table_switches_between_one_two_and_three_rows_per_agent() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host(
        "sheprd_theme",
        Data::map([
            ("background", "#ffffff".into()),
            ("surface", "#f8f9fa".into()),
            ("sidebar", "#f3f4f6".into()),
            ("foreground", "#111827".into()),
            ("muted", "#6b7280".into()),
            ("active", "#e5e7eb".into()),
            ("accent", "#2563eb".into()),
            ("on_accent", "#ffffff".into()),
        ]),
    );
    let ws = Data::map([
        ("id", "w1".into()),
        ("endpoint", "local".into()),
        ("host", "Local".into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("repo", "sheprd".into()),
        ("label", "fleet-rows".into()),
        ("branch", "feat/fleet-rows".into()),
        ("linked", true.into()),
        ("note", "Investigating multi-line fleet density".into()),
        ("local_folder", "/Users/alice/dev/sheprd".into()),
        ("backend", "herdr".into()),
        ("backend_label", "H1".into()),
        ("ahead", 2_f64.into()),
        ("behind", 1_f64.into()),
        ("pr", "#1935".into()),
    ]);
    let agent = Data::map([
        ("pane", "p-42".into()),
        ("endpoint", "local".into()),
        ("host", "Local".into()),
        ("workspace", "w1".into()),
        ("workspace_label", "fleet-rows".into()),
        ("project_name", "sheprd".into()),
        ("name", "Antigravity".into()),
        ("title", "Add row density toggle".into()),
        ("pane_name", "cargo test runner".into()),
        ("tab", "build".into()),
        ("status", "working".into()),
        ("state", "running tests".into()),
        ("backend_label", "H1".into()),
        ("unread", true.into()),
        ("drafted", true.into()),
        ("focused", true.into()),
    ]);
    workspace.set_host(
        "sheprd",
        Data::map([
            ("moonframe_layouts", true.into()),
            ("section", false.into()),
            ("sidebar_visible", true.into()),
            ("merge_hosts", true.into()),
            ("devices", Data::List(Vec::new())),
            ("workspaces", Data::List(vec![ws])),
            ("agents", Data::List(vec![agent])),
        ]),
    );
    workspace.send(
        "shell",
        "shell",
        Data::map([("set_window_layout", "fleet_table".into())]),
    );
    workspace.flush();

    let collect = |ws: &Workspace| -> Vec<String> {
        let slot = ws
            .slot("fleet_table")
            .unwrap_or_else(|| panic!("missing fleet_table slot"));
        assert!(slot.error().is_none(), "{:?}", slot.error());
        let view = slot
            .view()
            .unwrap_or_else(|| panic!("missing fleet_table view"));
        let mut out = Vec::new();
        texts(view, &mut out);
        out.into_iter().map(str::to_owned).collect()
    };

    // Default: 1 row per agent, with top-bar 1 / 2 / 3 selector buttons.
    let table_view = workspace
        .slot("fleet_table")
        .and_then(|s| s.view())
        .unwrap_or_else(|| panic!("missing fleet_table view"));
    assert!(
        has_list(table_view, "fleet-rows"),
        "expected fleet_table to virtualize agent rows with ui.list"
    );
    let one = collect(&workspace);
    for expected in [
        "FLEET TABLE",
        "Rows",
        "1",
        "2",
        "3",
        "Add row density toggle",
        "#1935",
    ] {
        assert!(
            one.iter().any(|t| t == expected),
            "expected `{expected}` in 1-row mode, got: {one:?}"
        );
    }
    assert!(
        !one.iter()
            .any(|t| t == "Investigating multi-line fleet density"),
        "1-row mode should not show line-2 note, got: {one:?}"
    );
    assert!(
        !one.iter().any(|t| t == "p-42"),
        "1-row mode should not show line-3 pane id, got: {one:?}"
    );

    // 2 rows per agent: reveals secondary context row without line-3 metadata.
    workspace.send(
        "fleet_table",
        "fleet_table",
        Data::map([("row_lines", 2_f64.into())]),
    );
    workspace.flush();
    let two = collect(&workspace);
    for expected in [
        "Investigating multi-line fleet density",
        "running tests",
        "↑2 ↓1",
        "unread · draft",
    ] {
        assert!(
            two.iter().any(|t| t == expected),
            "expected `{expected}` in 2-row mode, got: {two:?}"
        );
    }
    assert!(
        !two.iter().any(|t| t == "p-42"),
        "2-row mode should not show line-3 pane id, got: {two:?}"
    );

    // 3 rows per agent: reveals tertiary metadata/path row too.
    workspace.send(
        "fleet_table",
        "fleet_table",
        Data::map([("row_lines", 3_f64.into())]),
    );
    workspace.flush();
    let three = collect(&workspace);
    for expected in [
        "Investigating multi-line fleet density",
        "cargo test runner",
        "tab: build",
        "p-42",
        "↓1 behind",
    ] {
        assert!(
            three.iter().any(|t| t == expected),
            "expected `{expected}` in 3-row mode, got: {three:?}"
        );
    }

    // Invalid value is ignored, keeping 3-row mode intact.
    workspace.send(
        "fleet_table",
        "fleet_table",
        Data::map([("row_lines", 9_f64.into())]),
    );
    workspace.flush();
    let still_three = collect(&workspace);
    assert!(
        still_three.iter().any(|t| t == "p-42"),
        "invalid row_lines should keep 3-row mode, got: {still_three:?}"
    );

    // Switching back to 1 restores compact mode.
    workspace.send(
        "fleet_table",
        "fleet_table",
        Data::map([("row_lines", 1_f64.into())]),
    );
    workspace.flush();
    let back_to_one = collect(&workspace);
    assert!(
        !back_to_one
            .iter()
            .any(|t| t == "Investigating multi-line fleet density"),
        "switching back to 1 should hide line-2 note, got: {back_to_one:?}"
    );
}
