use super::*;
use gpui::{point, size};

const GAP: Pixels = px(6.);

fn widths(items: &[(Item, f32)]) -> Vec<(Item, Pixels)> {
    let mut widths: Vec<_> = items.iter().map(|&(item, w)| (item, px(w))).collect();
    widths.sort_by_key(|(item, _)| Item::PRIORITY.iter().position(|p| p == item));
    widths
}

fn hidden(items: &[Item]) -> Items {
    items.iter().copied().collect()
}

#[test]
fn nothing_leaves_a_bar_that_holds_everything() {
    let all = widths(&[
        (Item::SystemLoad, 100.),
        (Item::Theme, 60.),
        (Item::ReportIssue, 90.),
    ]);
    // 100 + 60 + 90 + three gaps.
    assert_eq!(
        choose(&all, px(268.), px(40.), GAP, Items::default()),
        Items::default()
    );
}

#[test]
fn the_least_important_items_leave_first() {
    let all = widths(&[
        (Item::SystemLoad, 100.),
        (Item::DeviceTags, 120.),
        (Item::Theme, 60.),
        (Item::Shortcuts, 80.),
        (Item::ReportIssue, 90.),
    ]);
    // Room for load, tags and theme beside the button, not for shortcuts.
    let room = px(100. + 120. + 60. + 3. * 6. + 40. + 6. + 10.);
    assert_eq!(
        choose(&all, room, px(40.), GAP, Items::default()),
        hidden(&[Item::Shortcuts, Item::ReportIssue])
    );
}

/// A small item lower down never jumps the queue: the order says who leaves.
#[test]
fn a_smaller_item_does_not_stay_in_place_of_a_more_important_one() {
    let all = widths(&[
        (Item::SystemLoad, 100.),
        (Item::DeviceTags, 300.),
        (Item::ReportIssue, 20.),
    ]);
    let room = px(100. + 6. + 40. + 6. + 50.);
    assert_eq!(
        choose(&all, room, px(40.), GAP, Items::default()),
        hidden(&[Item::DeviceTags, Item::ReportIssue])
    );
}

/// An item that left needs a little more than its own width to come back, so
/// a bar right at the edge settles instead of flickering.
#[test]
fn an_item_comes_back_only_with_room_to_spare() {
    let all = widths(&[(Item::SystemLoad, 100.), (Item::Theme, 60.)]);
    let exact = px(100. + 60. + 2. * 6.);
    let before = hidden(&[Item::Theme]);
    assert_eq!(choose(&all, exact, px(40.), GAP, before), before);
    assert_eq!(
        choose(&all, exact + RETURN_SLACK, px(40.), GAP, before),
        Items::default()
    );
    assert_eq!(
        choose(&all, exact, px(40.), GAP, Items::default()),
        Items::default()
    );
}

fn bounds(width: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(width), px(22.)))
}

const SPACING: Spacing = Spacing {
    gap: GAP,
    padding: px(12.),
};

/// The bar's own bounds, its fixed children and the message's minimum take
/// their share before any item, and the shelf closes once nothing is on it.
#[test]
fn measuring_counts_fixed_children_and_closes_an_empty_shelf() {
    let slots = [
        Slot::Absolute,
        Slot::Frame,
        Slot::Fixed,
        Slot::Elastic(px(160.)),
        Slot::Item(Item::Theme),
        Slot::Item(Item::ReportIssue),
    ];
    let present = hidden(&[Item::Theme, Item::ReportIssue]);
    let mut fit = Fit::default();
    // 24 padding + 80 version + 2 gaps + 160 message: 276 before the items.
    let narrow = [
        bounds(0.),
        bounds(400.),
        bounds(80.),
        bounds(0.),
        bounds(60.),
        bounds(90.),
    ];
    assert!(fit.measure(&slots, &narrow, present, SPACING));
    assert_eq!(fit.hidden, hidden(&[Item::ReportIssue]));
    fit.open = true;

    let wide = [
        bounds(0.),
        bounds(900.),
        bounds(80.),
        bounds(0.),
        bounds(60.),
        bounds(90.),
    ];
    assert!(fit.measure(&slots, &wide, present, SPACING));
    assert!(fit.hidden.is_empty());
    assert!(!fit.open);
    assert!(!fit.measure(&slots, &wide, present, SPACING));
}

/// An item that is no longer drawn anywhere, such as one switched off,
/// leaves the shelf with it.
#[test]
fn absent_items_are_not_kept_on_the_shelf() {
    let overflow = Overflow::default();
    overflow.0.borrow_mut().hidden = hidden(&[Item::Gpu, Item::Theme]);
    assert_eq!(
        overflow.hidden(hidden(&[Item::Theme])),
        hidden(&[Item::Theme])
    );
}
