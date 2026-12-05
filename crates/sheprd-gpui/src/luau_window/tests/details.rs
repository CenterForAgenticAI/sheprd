//! The details pane's notice for a workspace on a shared main checkout.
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
        _ => {}
    }
}

fn shown() -> anyhow::Result<Vec<String>> {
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
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.flush();
    let slot = workspace
        .slot("details")
        .unwrap_or_else(|| panic!("missing the details mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let mut found = Vec::new();
    texts(
        slot.view().unwrap_or_else(|| panic!("missing its view")),
        &mut found,
    );
    Ok(found.into_iter().map(str::to_owned).collect())
}

#[test]
fn a_focused_workspace_without_a_local_checkout_shows_the_empty_state() -> anyhow::Result<()> {
    let plain = shown()?;
    assert!(plain.iter().any(|text| text == "relay fix"), "{plain:?}");
    assert!(
        plain.iter().any(|text| text == "No local checkout"),
        "{plain:?}"
    );
    Ok(())
}
