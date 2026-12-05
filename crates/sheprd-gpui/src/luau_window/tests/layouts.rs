//! Verifies user-created custom layouts appear in the top-right Layout Switcher
//! select, mount their configured slots or `split-tree` arrangements, support
//! live Cmd-drag `pane_drop` moves, and preserve `region "body"`.
use super::Data;
use moonframe::moonframe_core::{Held, Node, Roots, Workspace};

fn texts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::Text(text) => found.push(&text.text),
        Node::Stack(stack) => {
            for child in &stack.children {
                texts(child, found);
            }
        }
        Node::Popover(popover) => {
            for child in &popover.anchor {
                texts(child, found);
            }
            texts(&popover.content, found);
        }
        _ => {}
    }
}

fn regions<'a>(node: &'a Node, names: &mut Vec<&'a str>) {
    match node {
        Node::View(view) if view.name == "sheprd" => {
            names.extend(view.props.get("region").and_then(Data::as_str));
        }
        Node::Stack(stack) => {
            for child in &stack.children {
                regions(child, names);
            }
        }
        Node::Split(split) => {
            for pane in &split.panes {
                for child in &pane.children {
                    regions(child, names);
                }
            }
        }
        _ => {}
    }
}

fn mounts<'a>(node: &'a Node, names: &mut Vec<&'a str>) {
    match node {
        Node::Mount(mount) => names.push(mount.as_str()),
        Node::Stack(stack) => {
            for child in &stack.children {
                mounts(child, names);
            }
        }
        Node::Split(split) => {
            for pane in &split.panes {
                for child in &pane.children {
                    mounts(child, names);
                }
            }
        }
        _ => {}
    }
}

fn custom_layout_host_data(created_seq: f64, last_created: Option<&str>) -> Data {
    let custom = Data::map([
        ("id", "custom:deep-review".into()),
        ("slug", "deep-review".into()),
        ("name", "Deep Review".into()),
        ("origin", "Custom · Top pipeline + settled agents".into()),
        ("icon", "sparkles".into()),
        ("custom", true.into()),
        (
            "left",
            Data::map([("mod", "settled_agents".into()), ("width", 344_f64.into())]),
        ),
        (
            "top",
            Data::map([("mod", "pipeline".into()), ("height", 220_f64.into())]),
        ),
        (
            "right",
            Data::map([("mod", "details".into()), ("width", 280_f64.into())]),
        ),
        ("show_activity_bar", true.into()),
        ("show_status_bar", true.into()),
    ]);
    let mut entries = vec![
        ("dir", "/tmp/.config/sheprd/layouts".into()),
        ("layouts", Data::List(vec![custom])),
        ("user_mods", Data::List(vec!["my_panel".into()])),
        ("created_seq", created_seq.into()),
        ("errors", Data::List(Vec::new())),
    ];
    if let Some(id) = last_created {
        entries.push(("last_created", id.into()));
    }
    Data::map(entries)
}

#[test]
fn user_created_layout_appears_in_switcher_and_auto_activates_with_body_intact() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host(
        "sheprd",
        Data::map([
            ("sidebar_visible", true.into()),
            ("agents_list", true.into()),
            ("workspaces", Data::List(Vec::new())),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.set_host(
        "sheprd_layouts",
        custom_layout_host_data(1.0, Some("custom:deep-review")),
    );
    workspace.flush();

    let shell = workspace.shell();
    assert!(shell.error().is_none(), "{:?}", shell.error());
    let view = shell.view().unwrap_or_else(|| panic!("missing shell view"));
    let mut found_texts = Vec::new();
    texts(view, &mut found_texts);
    assert!(
        found_texts.contains(&"Deep Review"),
        "expected active top-right trigger to display custom layout name, got: {found_texts:?}"
    );
    let mut found_regions = Vec::new();
    regions(view, &mut found_regions);
    assert!(
        found_regions.contains(&"body"),
        "expected custom layout to preserve `region \"body\"`, got: {found_regions:?}"
    );
    let mut found_mounts = Vec::new();
    mounts(view, &mut found_mounts);
    for expected in ["settled_agents", "pipeline", "details"] {
        assert!(
            found_mounts.contains(&expected),
            "expected custom layout to mount `{expected}`, got: {found_mounts:?}"
        );
    }
}

#[test]
fn cmd_drag_pane_drop_rearranges_split_tree_and_exposes_save_and_reset() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host(
        "sheprd",
        Data::map([
            ("sidebar_visible", true.into()),
            ("agents_list", true.into()),
            ("workspaces", Data::List(Vec::new())),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.flush();
    assert!(
        workspace.problems().is_empty(),
        "unexpected workspace problems: {:?}",
        workspace.problems()
    );

    // Holding Cmd (secondary) lights up the isolated `move_cue` mod.
    workspace.set_modifiers(Held {
        secondary: true,
        ..Held::default()
    });
    workspace.flush();
    let cue_view = workspace
        .slot("move_cue")
        .and_then(|slot| slot.view())
        .unwrap_or_else(|| panic!("missing move_cue view"));
    let mut cue_texts = Vec::new();
    texts(cue_view, &mut cue_texts);
    assert!(
        cue_texts.iter().any(|t| t.contains("Drag any pane")),
        "expected move_cue hint while secondary modifier is held, got: {cue_texts:?}"
    );

    // Dispatch a Cmd-drag hover + center drop swapping `settled_agents` onto `body`.
    let drop_msg = |phase: &str| {
        Data::map([
            ("action", "pane_drop".into()),
            ("layout_id", "settled_stream".into()),
            ("phase", phase.into()),
            ("target", "body".into()),
            (
                "carried",
                Data::map([
                    ("scope", "sheprd-window".into()),
                    ("pane", "settled_agents".into()),
                ]),
            ),
            ("x", 0.5_f64.into()),
            ("y", 0.5_f64.into()),
        ])
    };
    workspace.send("shell", "shell", drop_msg("over"));
    workspace.flush();
    workspace.send("shell", "shell", drop_msg("drop"));
    workspace.flush();

    let shell = workspace.shell();
    assert!(shell.error().is_none(), "{:?}", shell.error());
    let view = shell
        .view()
        .unwrap_or_else(|| panic!("missing shell view after pane_drop"));

    let mut found_texts = Vec::new();
    texts(view, &mut found_texts);
    assert!(
        found_texts.contains(&"Save Layout") && found_texts.contains(&"Reset"),
        "expected Save Layout and Reset pills after pane_drop, got: {found_texts:?}"
    );
    let mut found_regions = Vec::new();
    regions(view, &mut found_regions);
    assert!(
        found_regions.contains(&"body"),
        "expected body region to remain mounted after swap, got: {found_regions:?}"
    );
    let mut found_mounts = Vec::new();
    mounts(view, &mut found_mounts);
    assert!(
        found_mounts.contains(&"settled_agents"),
        "expected settled_agents to remain mounted after swap, got: {found_mounts:?}"
    );

    // Resetting clears the rearranged tree and hides Save Layout / Reset.
    workspace.send(
        "shell",
        "shell",
        Data::map([("reset_layout_tree", true.into())]),
    );
    workspace.flush();
    let reset_view = workspace
        .shell()
        .view()
        .unwrap_or_else(|| panic!("missing view after reset"));
    let mut after_reset = Vec::new();
    texts(reset_view, &mut after_reset);
    assert!(
        !after_reset.contains(&"Save Layout"),
        "expected Save Layout to hide after reset, got: {after_reset:?}"
    );
}

#[test]
fn custom_split_tree_layout_mounts_exact_leaves_with_body_intact() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let tree = Data::map([
        ("id", "root".into()),
        ("kind", "row".into()),
        (
            "a",
            Data::map([("id", "war_room".into()), ("kind", "leaf".into())]),
        ),
        (
            "b",
            Data::map([
                ("id", "right-col".into()),
                ("kind", "column".into()),
                (
                    "a",
                    Data::map([("id", "pipeline".into()), ("kind", "leaf".into())]),
                ),
                (
                    "b",
                    Data::map([("id", "body".into()), ("kind", "leaf".into())]),
                ),
            ]),
        ),
    ]);
    let custom = Data::map([
        ("id", "custom:ops-split".into()),
        ("slug", "ops-split".into()),
        ("name", "Ops Split".into()),
        ("origin", "Custom · Split-tree".into()),
        ("icon", "layout-grid".into()),
        ("custom", true.into()),
        ("tree", tree),
        ("show_activity_bar", true.into()),
        ("show_status_bar", true.into()),
    ]);
    workspace.set_host(
        "sheprd_layouts",
        Data::map([
            ("dir", "/tmp/.config/sheprd/layouts".into()),
            ("layouts", Data::List(vec![custom])),
            ("user_mods", Data::List(Vec::new())),
            ("created_seq", 2_f64.into()),
            ("last_created", "custom:ops-split".into()),
            ("errors", Data::List(Vec::new())),
        ]),
    );
    workspace.flush();

    let shell = workspace.shell();
    assert!(shell.error().is_none(), "{:?}", shell.error());
    let view = shell
        .view()
        .unwrap_or_else(|| panic!("missing shell view for tree layout"));
    let mut found_regions = Vec::new();
    regions(view, &mut found_regions);
    assert!(
        found_regions.contains(&"body"),
        "expected custom tree layout to preserve body region, got: {found_regions:?}"
    );
    let mut found_mounts = Vec::new();
    mounts(view, &mut found_mounts);
    for expected in ["war_room", "pipeline"] {
        assert!(
            found_mounts.contains(&expected),
            "expected custom tree layout to mount `{expected}`, got: {found_mounts:?}"
        );
    }
}

#[test]
fn full_canvas_overview_keeps_host_anchor_and_activates_overview_mod() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host(
        "sheprd_theme",
        Data::map([
            ("background", "#ffffff".into()),
            ("surface", "#ffffff".into()),
        ]),
    );
    workspace.set_host(
        "sheprd",
        Data::map([
            ("sidebar_visible", true.into()),
            ("agents_list", true.into()),
            ("workspaces", Data::List(Vec::new())),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.send(
        "shell",
        "shell",
        Data::map([("set_window_layout", "war_room".into())]),
    );
    workspace.flush();

    let shell = workspace.shell();
    assert!(shell.error().is_none(), "{:?}", shell.error());
    let view = shell
        .view()
        .unwrap_or_else(|| panic!("missing shell view in war_room"));
    let mut found_regions = Vec::new();
    regions(view, &mut found_regions);
    assert!(
        found_regions.contains(&"host"),
        "expected full-canvas war_room to keep `region \"host\"` mounted, got: {found_regions:?}"
    );
    let war_view = workspace
        .slot("war_room")
        .and_then(|slot| slot.view())
        .unwrap_or_else(|| panic!("missing war_room view"));
    let mut war_texts = Vec::new();
    texts(war_view, &mut war_texts);
    assert!(
        war_texts.contains(&"WAR ROOM"),
        "expected war_room to activate and render WAR ROOM heading, got: {war_texts:?}"
    );

    // Toggling Split Pane restores `region "body"` alongside `war_room`.
    workspace.send(
        "shell",
        "shell",
        Data::map([("toggle_overview_body", true.into())]),
    );
    workspace.flush();
    let split_view = workspace
        .shell()
        .view()
        .unwrap_or_else(|| panic!("missing split view"));
    let mut split_regions = Vec::new();
    regions(split_view, &mut split_regions);
    assert!(
        split_regions.contains(&"body") && split_regions.contains(&"host"),
        "expected split overview to mount both host and body, got: {split_regions:?}"
    );
}
