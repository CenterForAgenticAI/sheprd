//! Load the real shell and check the ancestors of its native page region.
use moonframe::{
    Data,
    moonframe_core::{Node, Pane, Roots, Split, Workspace},
};
use std::path::PathBuf;

fn contains_body(node: &Node) -> bool {
    let (found, background) = match node {
        Node::View(view) => (
            view.name == "sheprd" && view.id == "body",
            view.look.style.background,
        ),
        Node::Stack(stack) => (
            stack.children.iter().any(contains_body),
            stack.look.style.background,
        ),
        Node::Split(split) => {
            return split.panes.iter().any(|pane| {
                let found = pane.children.iter().any(contains_body);
                if found {
                    assert!(
                        pane.look.style.background.is_none(),
                        "pane covers native page"
                    );
                }
                found
            });
        }
        _ => return false,
    };
    if found {
        assert!(
            background.is_none(),
            "shell ancestor covers native page: {node:?}"
        );
    }
    found
}

#[test]
fn shell_leaves_native_pages_unpainted() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    for dark in [false, true] {
        let mut workspace = Workspace::open(Roots::new([root.clone()]), dark);
        // Supply an actual opaque color so an accidental shell background
        // cannot disappear merely because its provider has not started.
        workspace.set_host(
            "sheprd_theme",
            Data::map([("background", "#101419".into())]),
        );
        assert!(
            workspace.shell().error().is_none(),
            "{:?}",
            workspace.shell().error()
        );
        assert!(workspace.shell().view().is_some_and(contains_body));
    }
}

fn holds_details(node: &Node) -> bool {
    match node {
        Node::Mount(name) => name == "details",
        Node::Stack(stack) => stack.children.iter().any(holds_details),
        Node::Split(split) => split
            .panes
            .iter()
            .any(|pane| pane.children.iter().any(holds_details)),
        _ => false,
    }
}

/// The innermost split holding Details, as a layout may wrap the body in
/// splits of its own.
fn body_split(node: &Node) -> Option<&Split> {
    match node {
        Node::Split(split) => split
            .panes
            .iter()
            .find_map(|pane| pane.children.iter().find_map(body_split))
            .or_else(|| {
                split
                    .panes
                    .iter()
                    .any(|pane| pane.children.iter().any(holds_details))
                    .then_some(split)
            }),
        Node::Stack(stack) => stack.children.iter().find_map(body_split),
        Node::Panel(panel) => panel.children.iter().find_map(body_split),
        Node::List(list) => list.rows.iter().find_map(body_split),
        _ => None,
    }
}

fn details_pane(node: &Node) -> Option<&Pane> {
    match node {
        Node::Split(split) => split.panes.iter().find_map(|pane| {
            pane.children
                .iter()
                .find_map(details_pane)
                .or_else(|| pane.children.iter().any(holds_details).then_some(pane))
        }),
        Node::Stack(stack) => stack.children.iter().find_map(details_pane),
        Node::Panel(panel) => panel.children.iter().find_map(details_pane),
        Node::List(list) => list.rows.iter().find_map(details_pane),
        _ => None,
    }
}

/// The body split used one id, so moving Details to the other side reused
/// the terminals' remembered width for the pane. Each side now has its own
/// split state, and the Details pane keeps its fixed width and lower bound.
#[test]
fn each_details_side_keeps_its_own_split_state() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    for (left, split) in [(false, "body-right"), (true, "body-left")] {
        let mut workspace = Workspace::open(Roots::new([root.clone()]), true);
        workspace.set_host(
            "sheprd",
            Data::map([
                ("agents", Data::List(Vec::new())),
                ("details_left", left.into()),
                ("details_visible", true.into()),
                ("moonframe_tools", true.into()),
                ("workspaces", Data::List(Vec::new())),
            ]),
        );
        workspace.set_host(
            "sheprd_theme",
            Data::map([("background", "#101419".into())]),
        );
        workspace.flush();
        let slot = workspace.shell();
        assert!(slot.error().is_none(), "{:?}", slot.error());
        let Some(view) = slot.view() else {
            panic!("missing the shell view");
        };
        assert_eq!(
            body_split(view).and_then(|split| split.id.as_deref()),
            Some(split)
        );
        let Some(pane) = details_pane(view) else {
            panic!("missing the details pane");
        };
        assert_eq!(pane.size, Some(300.));
        assert_eq!(pane.min, Some(200.));
        assert_eq!(pane.max, None);
        assert!(pane.fixed);
    }
}
