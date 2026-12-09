//! The droplet drawer beside the Automations icon, driven by an OS file drag.
use super::section::{draw, window};
use super::*;
use gpui::{
    Bounds, ExternalPaths, FileDropEvent, Pixels, Point, TestAppContext, VisualTestContext, point,
    px,
};
use sheprd_automation::report::InputKind;
use std::{path::PathBuf, time::Duration};

const DRAWER: &str = "automations-droplet-drawer";

/// An approved script that takes the dropped files.
fn takes_files(name: &str) -> ScriptStatus {
    let mut script = script(name, ScriptState::Active);
    script.repo = None;
    script.triggers[0].title = Some(format!("Summarize {name}")); // i18n: data
    script.triggers[0].for_each = Some(InputKind::File);
    script
}

/// The section's window with `extra` scripts added to the fixture host.
fn shown(
    cx: &mut TestAppContext,
    extra: Vec<ScriptStatus>,
) -> (Bounds<Pixels>, &mut VisualTestContext) {
    let (view, cx) = window(cx);
    let mut status = status();
    status.scripts.extend(extra);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(status)),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
        });
    });
    draw(cx);
    let icon = cx.debug_bounds("activity-automations").unwrap();
    (icon, cx)
}

fn drag_file(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(FileDropEvent::Entered {
        position: at,
        paths: ExternalPaths(vec![PathBuf::from("/tmp/ms-hub-cycle.pdf")].into()),
    });
    draw(cx);
}

fn move_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(FileDropEvent::Pending { position: at });
    draw(cx);
}

/// Lets the drawer's open delay pass.
fn rest(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn a_file_dragged_elsewhere_opens_nothing(cx: &mut TestAppContext) {
    let (_, cx) = shown(cx, vec![takes_files("pdf")]);
    drag_file(cx, point(px(700.), px(400.)));
    move_to(cx, point(px(720.), px(420.)));
    rest(cx);
    assert!(cx.debug_bounds(DRAWER).is_none());
}

#[gpui::test]
fn nothing_opens_when_no_automation_takes_the_files(cx: &mut TestAppContext) {
    let (icon, cx) = shown(cx, Vec::new());
    drag_file(cx, icon.center());
    move_to(cx, icon.center());
    rest(cx);
    assert!(cx.debug_bounds(DRAWER).is_none());
}

#[gpui::test]
fn one_match_shows_a_card_beside_the_icon_after_a_rest(cx: &mut TestAppContext) {
    let (icon, cx) = shown(cx, vec![takes_files("pdf")]);
    drag_file(cx, icon.center());
    move_to(cx, icon.center());
    // Passing over the icon opens nothing yet.
    assert!(cx.debug_bounds(DRAWER).is_none());
    rest(cx);
    let drawer = cx.debug_bounds(DRAWER).unwrap();
    // Beside the icon, give or take pixel snapping.
    assert!(
        (drawer.origin.x - icon.right()).abs() <= px(1.),
        "{drawer:?}"
    );
    assert!((drawer.origin.y - icon.top()).abs() <= px(1.), "{drawer:?}");
    assert!(drawer.size.height < px(80.), "{drawer:?}");
    assert!(cx.debug_bounds("droplet-drawer-item-0").is_some());
    assert!(cx.debug_bounds("droplet-drawer-item-1").is_none());
    // The card names its target, kept narrow so the title has the room.
    let badge = cx.debug_bounds("droplet-target-badge").unwrap();
    assert!(badge.size.width <= px(110.), "{badge:?}");
}

#[gpui::test]
fn several_matches_list_and_close_when_the_pointer_leaves(cx: &mut TestAppContext) {
    let (icon, cx) = shown(cx, vec![takes_files("pdf"), takes_files("notes")]);
    drag_file(cx, icon.center());
    move_to(cx, icon.center());
    rest(cx);
    let first = cx.debug_bounds("droplet-drawer-item-0").unwrap();
    assert!(cx.debug_bounds("droplet-drawer-item-1").is_some());
    // The header names the lone file, so no row repeats it in a badge.
    assert!(cx.debug_bounds("droplet-target-badge").is_none());
    // Onto a row, across the strip between icon and drawer: it stays.
    move_to(cx, point(icon.right() + px(2.), icon.center().y));
    move_to(cx, first.center());
    assert!(cx.debug_bounds(DRAWER).is_some());
    // Away from both: it closes at once.
    move_to(cx, point(px(700.), px(400.)));
    assert!(cx.debug_bounds(DRAWER).is_none());
}

#[gpui::test]
fn right_to_left_the_drawer_opens_on_the_icons_left(cx: &mut TestAppContext) {
    crate::i18n::show(&sheprd_i18n::Pseudo::Bidi.locale());
    let (icon, cx) = shown(cx, vec![takes_files("pdf")]);
    drag_file(cx, icon.center());
    move_to(cx, icon.center());
    rest(cx);
    let drawer = cx.debug_bounds(DRAWER).unwrap();
    // It ends where the icon starts, leaving the icon free to drop on.
    assert!(
        (drawer.right() - icon.left()).abs() <= px(1.),
        "{drawer:?} {icon:?}"
    );
    assert!((drawer.origin.y - icon.top()).abs() <= px(1.), "{drawer:?}");
    let card = cx.debug_bounds("droplet-drawer-item-0").unwrap();
    assert!(card.right() <= icon.left(), "{card:?} {icon:?}");
}
