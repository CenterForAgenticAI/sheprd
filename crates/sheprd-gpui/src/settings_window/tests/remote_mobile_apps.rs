//! Settings > Remote control: the phone apps' links, under the Pair card.
use super::remote_control::{click, page};
use super::*;

#[gpui::test]
fn each_phone_app_opens_its_page(cx: &mut TestAppContext) {
    let (_, cx, edits) = page(cx);
    let pair = cx.debug_bounds("remote-pair-card").unwrap();
    let ios = cx.debug_bounds("remote-mobile-apps-ios").unwrap();
    assert!(ios.top() >= pair.bottom());
    for (button, url) in [
        ("remote-mobile-apps-ios", "https://sheprd.org/testflight/"),
        ("remote-mobile-apps-android", "https://sheprd.org/android/"),
    ] {
        click(cx, button);
        assert_eq!(cx.opened_url().as_deref(), Some(url));
    }
    assert!(edits.lock().unwrap().is_empty());
}
