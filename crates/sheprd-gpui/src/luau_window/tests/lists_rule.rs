//! The rule between the workspaces and the agents starts where the classic
//! window had it, and is the Moonframe window's own once dragged.
use super::Data;
use moonframe::moonframe_core::{Node, Roots, Workspace};

fn agents_height(node: &Node) -> Option<f32> {
    let Node::Stack(stack) = node else {
        return None;
    };
    if stack.look.class.iter().any(|c| c == "sheprd-agents-pane") {
        return stack.frame.height;
    }
    stack.children.iter().find_map(agents_height)
}

fn drawn(workspace: &mut Workspace) -> f32 {
    workspace.flush();
    workspace
        .shell()
        .view()
        .and_then(agents_height)
        .unwrap_or_else(|| panic!("the agents' pane is not drawn"))
}

fn sizes(workspace: &mut Workspace, agents_share: f64) {
    let sizes = Data::map([
        ("activity_bar", 44_f64.into()),
        ("agents_share", agents_share.into()),
        ("header", 34_f64.into()),
        ("left", 240_f64.into()),
        ("status_bar", 22_f64.into()),
        ("titlebar", 200_f64.into()),
    ]);
    workspace.send("shell", "shell", sizes);
}

fn rule(workspace: &mut Workspace, phase: &str, clicks: f64, dy: f64) {
    let pointer = Data::map([
        ("agents_edge", true.into()),
        ("phase", phase.into()),
        ("clicks", clicks.into()),
        ("dy", dy.into()),
    ]);
    workspace.send("shell", "shell", pointer);
}

#[test]
fn the_lists_start_at_the_classic_windows_split_until_the_rule_moves() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    sizes(&mut workspace, 0.5);
    let even = drawn(&mut workspace);
    sizes(&mut workspace, 0.3);
    let carried = drawn(&mut workspace);
    assert!((carried - even * 0.6).abs() < 1., "{carried} of {even}");

    // Dragged here, it no longer follows the classic window's.
    rule(&mut workspace, "down", 1., 0.);
    rule(&mut workspace, "move", 1., -40.);
    rule(&mut workspace, "up", 1., 0.);
    let dragged = drawn(&mut workspace);
    assert!((dragged - carried - 40.).abs() < 1., "{dragged}");
    sizes(&mut workspace, 0.4);
    assert_eq!(drawn(&mut workspace), dragged);

    // A double click shares the height evenly, as it always did.
    rule(&mut workspace, "down", 2., 0.);
    assert_eq!(drawn(&mut workspace), even);
}
