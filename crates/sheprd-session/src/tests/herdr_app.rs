use crate::herdr_app::{MAX_BYTES, MAX_TABS, Spaces};
use crate::panes::{Axis, Node, Share};
use serde_json::{Value, json};
use sheprd_backend::TerminalId;

fn id(name: &str) -> TerminalId {
    TerminalId::try_from(name.to_owned()).unwrap()
}

fn doc(root: Value) -> Value {
    json!({"spaces": [{"id": "space", "folder": "/project", "name": "test", "tabs": [
        {"id": "tab", "name": "", "root": root}
    ]}]})
}

fn block(terminal: &str) -> Value {
    json!({"type": "block", "content": {"terminal": terminal}})
}

#[test]
fn document_size_tab_count_tree_depth_and_pane_count_are_bounded() {
    let mut large = doc(block("t1"));
    large["extra"] = json!("x".repeat(MAX_BYTES));
    assert!(Spaces::read(large).is_none());
    let mut tabs = doc(block("t1"));
    let tab = tabs["spaces"][0]["tabs"][0].clone();
    tabs["spaces"][0]["tabs"] = json!(vec![tab; MAX_TABS + 1]);
    assert!(Spaces::read(tabs).is_none());
    let mut deep = block("t1");
    for _ in 0..17 {
        deep = json!({"type": "row", "children": [deep]});
    }
    assert!(Spaces::read(doc(deep)).is_none());
    let wide = json!({"type": "row", "children": vec![block("t1"); 17]});
    assert!(Spaces::read(doc(wide)).is_none());
    assert!(Spaces::read(doc(block("t1"))).is_some());
}

#[test]
fn ids_must_be_present_and_unique() {
    let twice = json!({"spaces": [
        {"id": "a", "folder": "/", "name": "", "tabs": []},
        {"id": "a", "folder": "/", "name": "", "tabs": []},
    ]});
    assert!(Spaces::read(twice).is_none());
    let empty = json!({"spaces": [{"id": "", "folder": "/", "name": "", "tabs": []}]});
    assert!(Spaces::read(empty).is_none());
}

#[test]
fn another_machines_space_is_not_local() {
    let value = json!({"spaces": [
        {"id": "here", "folder": "/", "name": "", "tabs": []},
        {"id": "mac/there", "folder": "/", "name": "", "tabs": []},
        {"id": "named", "machine": "mac", "folder": "/", "name": "", "tabs": []},
    ]});
    let spaces = Spaces::read(value).unwrap();
    let local: Vec<_> = (spaces.spaces().iter())
        .filter(|space| space.is_local())
        .map(|space| space.id())
        .collect();
    assert_eq!(local, ["here"]);
}

#[test]
fn a_split_becomes_binary_panes_with_herdrs_weights() {
    let root = json!({"type": "row", "children": [
        {"type": "block", "size": {"weight": 1.0}, "content": {"terminal": "t1"}},
        {"type": "column", "size": {"weight": 3.0}, "children": [
            block("t2"),
            {"type": "block", "size": {"px": 200}, "content": {"terminal": "t3"}},
        ]},
    ]});
    let spaces = Spaces::read(doc(root)).unwrap();
    let tab = &spaces.spaces()[0].tabs()[0];
    assert_eq!(tab.terminals(), ["t1", "t2", "t3"]);
    let panes = tab.panes(|address| TerminalId::new(address).ok()).unwrap();
    let expected = Node::Split {
        axis: Axis::Row,
        share: Share::at(0.25),
        first: Box::new(Node::Leaf(id("t1"))),
        second: Box::new(Node::Split {
            axis: Axis::Column,
            share: Share::at(0.5),
            first: Box::new(Node::Leaf(id("t2"))),
            second: Box::new(Node::Leaf(id("t3"))),
        }),
    };
    assert_eq!(panes.root(), &expected);
}

#[test]
fn panes_leave_out_terminals_not_kept_and_collapse_what_remains() {
    let root = json!({"type": "row", "children": [
        block("t1"),
        {"type": "column", "children": [block("t2"), block("t3")]},
        block("t2"),
    ]});
    let spaces = Spaces::read(doc(root)).unwrap();
    let tab = &spaces.spaces()[0].tabs()[0];
    // t3 is held elsewhere, and t2 shows once.
    let panes = tab
        .panes(|address| (address != "t3").then(|| id(address)))
        .unwrap();
    assert_eq!(panes.terminals(), [&id("t1"), &id("t2")]);
    assert!(
        tab.panes(|_| None).is_none(),
        "a tab keeping no terminal has no panes"
    );
}

#[test]
fn remap_points_local_spaces_at_recovered_terminals() {
    let mut spaces = Spaces::read(doc(block("t1"))).unwrap();
    spaces.remap(&[(id("t1"), id("t9"))].into_iter().collect());
    assert_eq!(spaces.spaces()[0].tabs()[0].terminals(), ["t9"]);
}
