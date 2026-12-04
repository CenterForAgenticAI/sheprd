use super::{Pick, SpaceSelection};
use gpui::Modifiers;

fn listed() -> Vec<String> {
    ["w0", "w1", "w2", "w3", "w4"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn ids(selection: &SpaceSelection) -> Vec<String> {
    selection.listed(&listed())
}

#[test]
fn the_first_cmd_click_keeps_the_focused_space() {
    let mut selection = SpaceSelection::default();
    selection.toggle("local", Some("w0"), "w2");
    assert_eq!(ids(&selection), ["w0", "w2"]);
    selection.toggle("local", Some("w0"), "w3");
    assert_eq!(ids(&selection), ["w0", "w2", "w3"]);
    // A second Cmd-click drops it.
    selection.toggle("local", Some("w0"), "w2");
    assert_eq!(ids(&selection), ["w0", "w3"]);
}

#[test]
fn cmd_clicking_the_focused_space_picks_it_alone() {
    let mut selection = SpaceSelection::default();
    selection.toggle("local", Some("w1"), "w1");
    assert_eq!(ids(&selection), ["w1"]);
    selection.toggle("local", Some("w1"), "w1");
    assert!(selection.is_empty(), "dropping the last ends the pick");
}

#[test]
fn shift_takes_the_range_from_the_anchor_either_way() {
    let mut selection = SpaceSelection::default();
    selection.extend("local", &listed(), Some("w1"), "w3");
    assert_eq!(ids(&selection), ["w1", "w2", "w3"]);
    // The anchor stays; the range follows the last Shift-click.
    selection.extend("local", &listed(), Some("w4"), "w0");
    assert_eq!(ids(&selection), ["w0", "w1"]);
    // A Cmd-click moves the anchor.
    selection.toggle("local", None, "w4");
    selection.extend("local", &listed(), None, "w2");
    assert_eq!(ids(&selection), ["w2", "w3", "w4"]);
}

#[test]
fn a_pick_on_another_host_starts_over() {
    let mut selection = SpaceSelection::default();
    selection.toggle("local", None, "w1");
    selection.toggle("ssh:a", None, "w2");
    assert!(!selection.contains("local", "w1"));
    assert!(selection.contains("ssh:a", "w2"));
    assert_eq!(selection.endpoint(), Some("ssh:a"));
}

#[test]
fn spaces_no_longer_listed_drop_out() {
    let mut selection = SpaceSelection::default();
    selection.extend("local", &listed(), Some("w0"), "w2");
    let fewer = ["w0".to_owned(), "w2".to_owned()];
    assert_eq!(selection.listed(&fewer), ["w0", "w2"]);
}

#[test]
fn modifiers_choose_the_pick() {
    assert_eq!(Pick::of(&Modifiers::default()), Pick::Plain);
    assert_eq!(Pick::of(&Modifiers::shift()), Pick::Range);
    assert_eq!(Pick::of(&crate::keymap::secondary_key()), Pick::Toggle);
}
