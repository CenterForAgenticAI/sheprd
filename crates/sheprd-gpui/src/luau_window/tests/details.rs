//! The details pane's rendering: empty state, Agents tab, VS Code-style
//! colored icons, Git status/diff coloring, and Material Icon Theme overrides.
use super::Data;
use moonframe::moonframe_core::{Action, Icon, Image, Node, Paint, Roots, Text, Workspace};

fn walk<'a>(node: &'a Node, visit: &mut impl FnMut(&'a Node)) {
    visit(node);
    match node {
        Node::Stack(stack) => {
            for child in &stack.children {
                walk(child, visit);
            }
        }
        Node::Split(split) => {
            for pane in &split.panes {
                for child in &pane.children {
                    walk(child, visit);
                }
            }
        }
        Node::Panel(panel) => {
            for child in &panel.actions {
                walk(child, visit);
            }
            for child in &panel.children {
                walk(child, visit);
            }
        }
        _ => {}
    }
}

fn texts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    walk(node, &mut |n| match n {
        Node::Text(text) => found.push(&text.text),
        Node::Badge(badge) => found.push(&badge.text),
        _ => {}
    });
}

fn icons(node: &Node) -> Vec<&Icon> {
    let mut found = Vec::new();
    walk(node, &mut |n| {
        if let Node::Icon(icon) = n {
            found.push(icon);
        }
    });
    found
}

fn images(node: &Node) -> Vec<&Image> {
    let mut found = Vec::new();
    walk(node, &mut |n| {
        if let Node::Image(image) = n {
            found.push(image);
        }
    });
    found
}

fn text_nodes(node: &Node) -> Vec<&Text> {
    let mut found = Vec::new();
    walk(node, &mut |n| {
        if let Node::Text(text) = n {
            found.push(text);
        }
    });
    found
}

fn fixed_rgb(node: &moonframe::moonframe_core::Style) -> Option<u32> {
    match node.color?.paint {
        Paint::Fixed(shade) => Some(shade.dark >> 8),
        Paint::Token(_) => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
struct FocusTarget {
    pane: String,
    endpoint: String,
    to: Option<String>,
}

fn focus_targets(node: &Node, found: &mut Vec<FocusTarget>) {
    walk(node, &mut |n| {
        if let Node::Stack(stack) = n
            && let Some(Action::Send { to, msg }) = &stack.action
            && let Some(pane) = msg.get("focus_pane").and_then(Data::as_str)
            && let Some(endpoint) = msg.get("endpoint").and_then(Data::as_str)
        {
            found.push(FocusTarget {
                pane: pane.to_owned(),
                endpoint: endpoint.to_owned(),
                to: to.clone(),
            });
        }
    });
}

fn open_details_workspace() -> anyhow::Result<(tempfile::TempDir, Workspace)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let fixture = tempfile::tempdir()?;
    let components = fixture.path().join("components");
    std::fs::create_dir_all(&components)?;
    std::fs::write(
        components.join("commit-graph.luau"),
        r#"return component {
            title = "Commit graph test fixture",
            category = "Tests",
            description = "Stub for the application-provided commit graph.",
            build = function(_)
                return ui.text { "Commit graph" }
            end,
        }"#,
    )?;
    let workspace = Workspace::open(Roots::new([root, fixture.path().to_path_buf()]), true);
    Ok((fixture, workspace))
}

fn set_local_workspace(workspace: &mut Workspace) {
    let row = vec![
        ("id", "w1".into()),
        ("endpoint", "local".into()),
        ("label", "sheprd".into()),
        ("focused", true.into()),
        ("local_folder", "/repo".into()),
    ];
    workspace.set_host(
        "sheprd",
        Data::map([
            ("workspaces", Data::List(vec![Data::map(row)])),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.set_host(
        "sheprd_theme",
        Data::map([
            ("added", "#3fb950".into()),
            ("removed", "#f85149".into()),
            ("dirty", "#d29922".into()),
            ("dirty_ink", "#e3b341".into()),
            ("muted", "#8b949e".into()),
            ("subtext", "#9da5b4".into()),
            ("accent", "#58a6ff".into()),
            ("sidebar", "#161b22".into()),
        ]),
    );
    workspace.set_host(
        "sheprd_details",
        Data::map([
            ("scope", "/repo".into()),
            ("directory", "crates".into()),
            ("parent", "".into()),
            ("repos", Data::List(vec!["/repo".into()])),
            (
                "files",
                Data::List(vec![
                    Data::map([
                        ("name", ".github".into()),
                        ("dir", true.into()),
                        ("relative", "crates/.github".into()),
                    ]),
                    Data::map([
                        ("name", "src".into()),
                        ("dir", true.into()),
                        ("relative", "crates/src".into()),
                        ("git_status", "M".into()),
                    ]),
                    Data::map([
                        ("name", "target".into()),
                        ("dir", true.into()),
                        ("relative", "crates/target".into()),
                        ("ignored", true.into()),
                    ]),
                    Data::map([
                        ("name", "Cargo.toml".into()),
                        ("dir", false.into()),
                        ("relative", "crates/Cargo.toml".into()),
                    ]),
                    Data::map([
                        ("name", "main.rs".into()),
                        ("dir", false.into()),
                        ("relative", "crates/main.rs".into()),
                        ("git_status", "M".into()),
                        ("added", "14".into()),
                        ("removed", "3".into()),
                    ]),
                    Data::map([
                        ("name", "new.ts".into()),
                        ("dir", false.into()),
                        ("relative", "crates/new.ts".into()),
                        ("git_status", "?".into()),
                    ]),
                    Data::map([
                        ("name", "conflict.md".into()),
                        ("dir", false.into()),
                        ("relative", "crates/conflict.md".into()),
                        ("git_status", "U".into()),
                    ]),
                    Data::map([
                        ("name", ".env".into()),
                        ("dir", false.into()),
                        ("relative", "crates/.env".into()),
                        ("ignored", true.into()),
                    ]),
                ]),
            ),
            (
                "git",
                Data::map([
                    ("path", "/repo".into()),
                    ("branch", "main".into()),
                    (
                        "changes",
                        Data::List(vec![
                            Data::map([
                                ("path", "src/main.rs".into()),
                                ("status", "M".into()),
                                ("counts", Data::List(vec!["9".into(), "2".into()])),
                            ]),
                            Data::map([("path", "docs/README.md".into()), ("status", "??".into())]),
                        ]),
                    ),
                    ("log", Data::List(Vec::new())),
                ]),
            ),
        ]),
    );
}

fn open_details(
    agents: Vec<Data>,
    tab: Option<&str>,
) -> anyhow::Result<(Vec<String>, Vec<FocusTarget>)> {
    let (_fixture, mut workspace) = open_details_workspace()?;
    let row = vec![
        ("id", "w9".into()),
        ("endpoint", "local".into()),
        ("label", "relay fix".into()),
        ("focused", true.into()),
        ("shared_with", "sheprd".into()),
    ];
    workspace.set_host(
        "sheprd",
        Data::map([
            ("workspaces", Data::List(vec![Data::map(row)])),
            ("agents", Data::List(agents)),
        ]),
    );
    workspace.flush();
    if let Some(tab) = tab {
        workspace.send("details", "details", Data::map([("tab", tab.into())]));
        workspace.flush();
    }
    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing its view"));
    let mut found = Vec::new();
    texts(view, &mut found);
    let mut targets = Vec::new();
    focus_targets(view, &mut targets);
    Ok((found.into_iter().map(str::to_owned).collect(), targets))
}

#[test]
fn a_focused_workspace_without_a_local_checkout_shows_the_empty_state() -> anyhow::Result<()> {
    let (plain, _) = open_details(Vec::new(), None)?;
    assert!(plain.iter().any(|text| text == "relay fix"), "{plain:?}");
    assert!(
        plain.iter().any(|text| text == "No local checkout"),
        "{plain:?}"
    );
    Ok(())
}

#[test]
fn files_tab_renders_colored_icons_status_badges_and_diff_counts_without_material()
-> anyhow::Result<()> {
    let (_fixture, mut workspace) = open_details_workspace()?;
    set_local_workspace(&mut workspace);
    workspace.send("details", "details", Data::map([("tab", "files".into())]));
    workspace.flush();

    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing its view"));

    // Built-in icons are used when `app.material` is nil (no Material images).
    assert!(images(view).is_empty());
    let all_icons = icons(view);
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "folder-git-2" && fixed_rgb(&icon.look.style).is_some()),
        "expected colored folder-git-2 for .github: {all_icons:?}"
    );
    assert!(
        all_icons.iter().any(|icon| icon.name.name() == "settings-2"
            && fixed_rgb(&icon.look.style) == Some(0xde6e3c)),
        "expected Rust-orange settings-2 for Cargo.toml"
    );
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "code" && fixed_rgb(&icon.look.style) == Some(0xde6e3c)),
        "expected Rust-orange code icon for main.rs"
    );
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "code" && fixed_rgb(&icon.look.style) == Some(0x3178c6)),
        "expected TypeScript-blue code icon for new.ts"
    );
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "book-open"
                && fixed_rgb(&icon.look.style) == Some(0x42a5f5)),
        "expected sky-blue book-open icon for conflict.md"
    );
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "sliders-horizontal"
                && icon.look.style.opacity == Some(0.55)),
        "expected dimmed icon for gitignored .env"
    );

    let all_texts = text_nodes(view);
    let find_text = |label: &str| {
        all_texts
            .iter()
            .find(|node| node.text == label)
            .copied()
            .unwrap_or_else(|| panic!("missing text `{label}`"))
    };

    // Modified file label, badge, and colored diff counts.
    assert_eq!(fixed_rgb(&find_text("main.rs").look.style), Some(0xe3b341));
    assert_eq!(fixed_rgb(&find_text("M").look.style), Some(0xe3b341));
    assert_eq!(fixed_rgb(&find_text("+14").look.style), Some(0x3fb950));
    assert_eq!(fixed_rgb(&find_text("-3").look.style), Some(0xf85149));
    // Untracked file label and `U` badge in green.
    assert_eq!(fixed_rgb(&find_text("new.ts").look.style), Some(0x3fb950));
    assert_eq!(fixed_rgb(&find_text("U").look.style), Some(0x3fb950));
    // Conflict file label and `!` badge in red.
    assert_eq!(
        fixed_rgb(&find_text("conflict.md").look.style),
        Some(0xf85149)
    );
    assert_eq!(fixed_rgb(&find_text("!").look.style), Some(0xf85149));
    // Rolled-up dirty folder label and `•` dot in dirty color.
    assert_eq!(fixed_rgb(&find_text("src").look.style), Some(0xe3b341));
    assert_eq!(fixed_rgb(&find_text("•").look.style), Some(0xe3b341));
    // Ignored folder and file are muted + dimmed.
    let target = find_text("target");
    assert_eq!(fixed_rgb(&target.look.style), Some(0x8b949e));
    assert_eq!(target.look.style.opacity, Some(0.65));

    // Reveal tooltip is platform-neutral (not hardcoded to Finder).
    let mut reveal_tooltip = None;
    walk(view, &mut |node| {
        if let Node::Stack(stack) = node
            && stack.look.class.iter().any(|c| c == "details-reveal")
        {
            reveal_tooltip = stack.extras.tooltip.clone();
        }
    });
    assert_eq!(reveal_tooltip.as_deref(), Some("Reveal in file manager"));
    Ok(())
}

#[test]
fn git_changes_tab_renders_colored_icons_status_and_counts() -> anyhow::Result<()> {
    let (_fixture, mut workspace) = open_details_workspace()?;
    set_local_workspace(&mut workspace);
    workspace.flush();

    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing its view"));

    let all_icons = icons(view);
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "code" && fixed_rgb(&icon.look.style) == Some(0xde6e3c)),
        "expected Rust icon in Git Changes"
    );
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "book-open"
                && fixed_rgb(&icon.look.style) == Some(0x42a5f5)),
        "expected README icon in Git Changes"
    );

    let all_texts = text_nodes(view);
    let find_text = |label: &str| {
        all_texts
            .iter()
            .find(|node| node.text == label)
            .copied()
            .unwrap_or_else(|| panic!("missing text `{label}`"))
    };
    assert_eq!(fixed_rgb(&find_text("M").look.style), Some(0xe3b341));
    assert_eq!(
        fixed_rgb(&find_text("src/main.rs").look.style),
        Some(0xe3b341)
    );
    assert_eq!(fixed_rgb(&find_text("+9").look.style), Some(0x3fb950));
    assert_eq!(fixed_rgb(&find_text("-2").look.style), Some(0xf85149));
    assert_eq!(fixed_rgb(&find_text("??").look.style), Some(0x3fb950));
    assert_eq!(
        fixed_rgb(&find_text("docs/README.md").look.style),
        Some(0x3fb950)
    );
    Ok(())
}

#[test]
fn material_pack_overrides_builtin_icons_when_installed() -> anyhow::Result<()> {
    let (_fixture, mut workspace) = open_details_workspace()?;
    set_local_workspace(&mut workspace);
    workspace.set_host(
        "material",
        Data::map([
            ("dir", "/cache/material".into()),
            ("icons", Data::map([("rust.png", true.into())])),
            (
                "folders",
                Data::map([
                    ("names", Data::map([("src", 1.0.into())])),
                    (
                        "styles",
                        Data::List(vec![Data::List(vec![
                            "folder-src.png".into(),
                            "folder-src-open.png".into(),
                        ])]),
                    ),
                ]),
            ),
        ]),
    );
    workspace.send("details", "details", Data::map([("tab", "files".into())]));
    workspace.flush();

    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing its view"));

    let srcs: Vec<&str> = images(view)
        .into_iter()
        .map(|img| img.src.as_str())
        .collect();
    assert!(srcs.contains(&"/cache/material/rust.png"), "{srcs:?}");
    assert!(srcs.contains(&"/cache/material/folder-src.png"), "{srcs:?}");
    // Unmatched files still fall back to colored built-in icons.
    let all_icons = icons(view);
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "code" && fixed_rgb(&icon.look.style) == Some(0x3178c6)),
        "expected built-in TypeScript fallback for new.ts"
    );
    Ok(())
}

#[test]
fn agents_tab_shows_title_activity_and_status_without_vendor_name() -> anyhow::Result<()> {
    let agents = vec![
        Data::map([
            ("pane", "p1".into()),
            ("workspace", "w9".into()),
            ("endpoint", "local".into()),
            ("name", "Antigravity".into()),
            ("title", "Improve details agents panel".into()),
            ("activity", "Editing details/main.luau".into()),
            ("status", "working".into()),
            ("focused", true.into()),
            ("core", false.into()),
        ]),
        Data::map([
            ("pane", "t-2".into()),
            ("workspace", "w9".into()),
            ("endpoint", "local".into()),
            ("name", "Antigravity".into()),
            ("title", "Fix relay flush".into()),
            ("activity", "Should I push the branch?".into()),
            ("status", "blocked".into()),
            ("unread", true.into()),
            ("core", true.into()),
        ]),
        // Another host with the same workspace id must be filtered out.
        Data::map([
            ("pane", "p99".into()),
            ("workspace", "w9".into()),
            ("endpoint", "remote-box".into()),
            ("name", "Claude Code".into()),
            ("title", "Remote work".into()),
            ("activity", "Running tests".into()),
            ("status", "working".into()),
        ]),
    ];

    let (shown, targets) = open_details(agents, Some("agents"))?;
    assert!(
        shown.iter().any(|t| t == "Improve details agents panel"),
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|t| t == "Editing details/main.luau"),
        "{shown:?}"
    );
    assert!(shown.iter().any(|t| t == "working"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Fix relay flush"), "{shown:?}");
    assert!(
        shown.iter().any(|t| t == "Should I push the branch?"),
        "{shown:?}"
    );
    assert!(shown.iter().any(|t| t == "blocked"), "{shown:?}");
    assert!(
        !shown.iter().any(|t| t == "Antigravity"),
        "vendor name should not be rendered when a title exists: {shown:?}"
    );
    assert!(
        !shown.iter().any(|t| t == "Remote work"),
        "other endpoints must not bleed into focused workspace agents: {shown:?}"
    );
    assert_eq!(
        targets,
        vec![
            FocusTarget {
                pane: "p1".into(),
                endpoint: "local".into(),
                to: Some("provider:sheprd".into()),
            },
            FocusTarget {
                pane: "t-2".into(),
                endpoint: "local".into(),
                to: Some("provider:sheprd".into()),
            },
        ]
    );
    Ok(())
}

#[test]
fn agents_tab_falls_back_gracefully_when_title_and_activity_are_absent() -> anyhow::Result<()> {
    let agents = vec![Data::map([
        ("pane", "p3".into()),
        ("workspace", "w9".into()),
        ("endpoint", "local".into()),
        ("name", "Builder".into()),
        ("status", "idle".into()),
    ])];

    let (shown, targets) = open_details(agents, Some("agents"))?;
    assert!(shown.iter().any(|t| t == "Builder"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "idle"), "{shown:?}");
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].pane, "p3");
    Ok(())
}

#[test]
fn agents_tab_status_marks_use_agent_status_colors() -> anyhow::Result<()> {
    let (_fixture, mut workspace) = open_details_workspace()?;
    let row = vec![
        ("id", "w9".into()),
        ("endpoint", "local".into()),
        ("label", "relay fix".into()),
        ("focused", true.into()),
    ];
    workspace.set_host(
        "sheprd",
        Data::map([
            ("workspaces", Data::List(vec![Data::map(row)])),
            (
                "agents",
                Data::List(vec![
                    Data::map([
                        ("pane", "p1".into()),
                        ("workspace", "w9".into()),
                        ("endpoint", "local".into()),
                        ("title", "Working task".into()),
                        ("status", "working".into()),
                    ]),
                    Data::map([
                        ("pane", "p2".into()),
                        ("workspace", "w9".into()),
                        ("endpoint", "local".into()),
                        ("title", "Finished task".into()),
                        ("status", "done".into()),
                    ]),
                ]),
            ),
        ]),
    );
    workspace.set_host(
        "sheprd_theme",
        Data::map([
            ("dirty_ink", "#e3b341".into()),
            ("warning", "#f0c674".into()),
            ("success", "#b5bd68".into()),
            (
                "status",
                Data::map([("working", "#f0c674".into()), ("done", "#b5bd68".into())]),
            ),
        ]),
    );
    workspace.flush();
    workspace.send("details", "details", Data::map([("tab", "agents".into())]));
    workspace.flush();

    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing its view"));
    let all_icons = icons(view);
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "loader-circle"
                && fixed_rgb(&icon.look.style) == Some(0xf0c674)),
        "expected working loader-circle mark to use agent status color: {all_icons:?}"
    );
    assert!(
        all_icons
            .iter()
            .any(|icon| icon.name.name() == "circle-check"
                && fixed_rgb(&icon.look.style) == Some(0xb5bd68)),
        "expected done circle-check mark to use agent status color: {all_icons:?}"
    );
    Ok(())
}
