//! `ui tour` against a headless window.
use super::*;
use crate::{
    menu::Page,
    sidebar::layout_tests::fixture_window,
    tour::{Chapter, Stage},
};

#[gpui::test]
fn ui_tour_opens_the_deck_at_a_chapter_unless_a_dialog_holds_the_window(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    // Off by default until enabled under Settings > Labs.
    let disabled = cx
        .cx
        .update(|cx| ui(call(UiOp::Tour { chapter: None }), cx));
    assert!(
        matches!(
            disabled,
            Response::Error {
                code: ErrorCode::Unsupported,
                ..
            }
        ),
        "{disabled:?}"
    );
    view.update(cx, |view, _| view.config.features.onboarding_tour = true);
    let shown = cx.cx.update(|cx| {
        ui(
            call(UiOp::Tour {
                chapter: Some(Chapter::Chats),
            }),
            cx,
        )
    });
    assert!(matches!(shown, Response::Done { .. }), "{shown:?}");
    view.read_with(cx, |view, _| {
        assert!(view.tour.is_open());
        assert_eq!(view.tour.stage(), Some(Stage::Deck(Chapter::Chats)));
    });
    // Without a chapter it starts at the beginning.
    let shown = cx
        .cx
        .update(|cx| ui(call(UiOp::Tour { chapter: None }), cx));
    assert!(matches!(shown, Response::Done { .. }), "{shown:?}");
    view.read_with(cx, |view, _| {
        assert_eq!(view.tour.stage(), Some(Stage::Deck(Chapter::Welcome)));
    });
    // Moonframe draws its own chrome, which the tour does not know.
    view.update(cx, |view, _| view.hosted = true);
    let refused = cx
        .cx
        .update(|cx| ui(call(UiOp::Tour { chapter: None }), cx));
    assert!(
        matches!(
            refused,
            Response::Error {
                code: ErrorCode::Unsupported,
                ..
            }
        ),
        "{refused:?}"
    );
    view.update(cx, |view, _| {
        view.hosted = false;
        view.menu.page = Some(Page::About);
    });
    // A menu that closes on dismissal gives way to the tour.
    let shown = cx
        .cx
        .update(|cx| ui(call(UiOp::Tour { chapter: None }), cx));
    assert!(matches!(shown, Response::Done { .. }), "{shown:?}");
    view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
}
