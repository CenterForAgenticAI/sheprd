//! The details pane's notice for a workspace on a shared main checkout and
//! its Agents tab rendering.
use super::Data;
use moonframe::moonframe_core::{Action, Node, Roots, Workspace};

fn texts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::Text(text) => found.push(&text.text),
        Node::Badge(badge) => found.push(&badge.text),
        Node::Stack(stack) => {
            for child in &stack.children {
                texts(child, found);
            }
        }
        _ => {}
    }
}

#[derive(Debug, PartialEq, Eq)]
struct FocusTarget {
    pane: String,
    endpoint: String,
    to: Option<String>,
}

fn focus_targets(node: &Node, found: &mut Vec<FocusTarget>) {
    if let Node::Stack(stack) = node {
        if let Some(Action::Send { to, msg }) = &stack.action
            && let Some(pane) = msg.get("focus_pane").and_then(Data::as_str)
            && let Some(endpoint) = msg.get("endpoint").and_then(Data::as_str)
        {
            found.push(FocusTarget {
                pane: pane.to_owned(),
                endpoint: endpoint.to_owned(),
                to: to.clone(),
            });
        }
        for child in &stack.children {
            focus_targets(child, found);
        }
    }
}

fn open_details(
    agents: Vec<Data>,
    tab: Option<&str>,
) -> anyhow::Result<(Vec<String>, Vec<FocusTarget>)> {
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
    let mut workspace = Workspace::open(Roots::new([root, fixture.path().to_path_buf()]), true);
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
