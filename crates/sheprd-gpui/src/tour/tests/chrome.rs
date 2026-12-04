use super::*;
use gpui::Point;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

#[test]
fn each_spot_lights_its_own_part_of_the_window() {
    let chrome = layout();
    assert_eq!(
        chrome.area(Spot::ActivityBar),
        Some(rect(0., 40., 44., 660.))
    );
    assert_eq!(chrome.area(Spot::Sidebar), Some(rect(44., 40., 256., 660.)));
    assert_eq!(chrome.area(Spot::Tabs), Some(rect(300., 40., 700., 30.)));
    assert_eq!(
        chrome.area(Spot::StatusBar),
        Some(rect(300., 676., 700., 24.))
    );
}

#[test]
fn hidden_parts_are_not_lit() {
    let mut chrome = layout();
    chrome.status_bar = None;
    chrome.activity_bar = false;
    // Strips that step aside, as in zen mode, leave no tabs to point at.
    chrome.tabs = None;
    assert_eq!(chrome.area(Spot::Tabs), None);
    assert_eq!(chrome.area(Spot::StatusBar), None);
    assert_eq!(chrome.area(Spot::ActivityBar), None);
    // Without the bar the sidebar takes the whole left column.
    assert_eq!(chrome.area(Spot::Sidebar), Some(rect(0., 40., 300., 660.)));
    // A hidden sidebar leaves the bar alone, and nothing to light beside it.
    chrome.activity_bar = true;
    chrome.column = rect(44., 40., 956., 660.);
    assert_eq!(
        chrome.area(Spot::ActivityBar),
        Some(rect(0., 40., 44., 660.))
    );
    assert_eq!(chrome.area(Spot::Sidebar), None);
}

#[test]
fn a_right_to_left_window_lights_the_column_on_the_right() {
    let mut chrome = layout();
    chrome.column = rect(0., 40., 700., 660.);
    assert_eq!(
        chrome.area(Spot::ActivityBar),
        Some(rect(956., 40., 44., 660.))
    );
    assert_eq!(
        chrome.area(Spot::Sidebar),
        Some(rect(700., 40., 256., 660.))
    );
}

#[test]
fn the_bubble_stays_beside_its_light_and_inside_the_window() {
    let chrome = layout();
    let viewport = size(px(1000.), px(700.));
    let height = px(150.);
    let bubble = size(px(300.), height);
    let inside = |origin: Point<Pixels>| {
        origin.x >= px(0.)
            && origin.y >= px(0.)
            && origin.x + px(300.) <= viewport.width
            && origin.y + height <= viewport.height
    };
    // Past the sidebar's end, clear of it.
    let sidebar = chrome.area(Spot::Sidebar).unwrap();
    let origin = render::bubble_origin(sidebar, viewport, bubble);
    assert!(origin.x >= sidebar.right() && inside(origin), "{origin:?}");
    // Under the tabs, and over the status bar.
    let tabs = chrome.area(Spot::Tabs).unwrap();
    let origin = render::bubble_origin(tabs, viewport, bubble);
    assert!(origin.y >= tabs.bottom() && inside(origin), "{origin:?}");
    let status = chrome.area(Spot::StatusBar).unwrap();
    let origin = render::bubble_origin(status, viewport, bubble);
    assert!(
        origin.y + height <= status.top() && inside(origin),
        "{origin:?}"
    );
    // In a window too small for it, the bubble still starts inside.
    let tiny = size(px(200.), px(120.));
    let origin = render::bubble_origin(sidebar, tiny, bubble);
    assert!(origin.x >= px(0.) && origin.y >= px(0.), "{origin:?}");
}

#[test]
fn tabs_below_the_groups_are_lit_where_they_are_drawn() {
    let mut chrome = layout();
    chrome.tabs = Some(rect(300., 646., 700., 30.));
    let tabs = chrome.area(Spot::Tabs).unwrap();
    assert_eq!(tabs, rect(300., 646., 700., 30.));
    // Its bubble goes above, where there is room.
    let origin = render::bubble_origin(tabs, size(px(1000.), px(700.)), size(px(300.), px(150.)));
    assert!(origin.y + px(150.) <= tabs.top(), "{origin:?}");
}
