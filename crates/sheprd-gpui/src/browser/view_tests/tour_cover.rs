//! On Windows native pages draw above everything the window paints, so they
//! hide while the welcome tour dims the window, and until it has faded out.
use super::*;

#[gpui::test]
fn the_tour_covers_every_page_until_it_has_faded(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    view.update(cx, |view, _| view.config.features.onboarding_tour = true);
    draw(cx);
    assert!(view.read_with(cx, |view, _| !view.pages_covered()));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_tour(crate::tour::Chapter::Welcome, window, cx);
        })
    });
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.pages_covered()));
    // Closing leaves it drawn while it fades; pages stay hidden till then.
    view.update(cx, |view, _| view.tour.close());
    assert!(view.read_with(cx, |view, _| view.pages_covered()));
    draw(cx);
    assert!(view.read_with(cx, |view, _| !view.pages_covered()));
}
