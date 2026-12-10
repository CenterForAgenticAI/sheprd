//! The `onboarding_tour` Labs flag: off by default so beta builds stay quiet
//! until the tour is ready, and turning it on brings back the first-run offer
//! without having spent the record while off.
use super::*;
use crate::{controls::Command, sidebar::layout_tests::fixture_window};

#[gpui::test]
fn tour_is_off_by_default_and_does_not_spend_the_offer(cx: &mut gpui::TestAppContext) {
    assert!(!crate::config::Config::default().features.onboarding_tour);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tour.json");
    cx.update(|cx| Offer::unasked(Some(path.clone())).install(cx));
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.active = true;
            view.tick_tour(window, cx);
            assert!(!view.tour.is_open());
            assert!(!view.open_tour(Chapter::Welcome, window, cx));
            view.command(Command::TakeTour, window, cx);
            assert!(!view.tour.is_open());
        })
    });
    cx.run_until_parked();
    assert!(!path.exists(), "off by default must not spend the offer");

    // Enabling the Labs flag lets the pending first-run offer open once.
    view.update(cx, |view, _| view.config.features.onboarding_tour = true);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.tick_tour(window, cx));
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.tour.is_open());
        assert_eq!(view.tour.stage(), Some(Stage::Deck(Chapter::Welcome)));
    });
    assert!(path.exists());
}

#[gpui::test]
fn turning_the_flag_off_closes_an_open_tour(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.onboarding_tour = true;
        view
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.open_tour(Chapter::Welcome, window, cx));
            assert!(view.tour.is_open());
            view.config.features.onboarding_tour = false;
            view.tick_tour(window, cx);
            assert!(!view.tour.is_open());
        })
    });
}

#[gpui::test]
fn turning_the_flag_off_behind_a_dialog_keeps_the_dialogs_focus(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.onboarding_tour = true;
        view
    });
    let pane = cx.update(|_, cx| cx.focus_handle());
    let dialog = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| {
        window.focus(&pane, cx);
        view.update(cx, |view, cx| {
            assert!(view.open_tour(Chapter::Welcome, window, cx));
            // A dialog opens over the tour and takes the keyboard.
            view.menu.page = Some(crate::menu::Page::About);
            window.focus(&dialog, cx);
            view.config.features.onboarding_tour = false;
            view.tick_tour(window, cx);
            assert!(!view.tour.is_open());
            assert_eq!(view.tour.stage(), None);
            assert!(
                dialog.is_focused(window),
                "disabling the flag must not steal focus from the dialog"
            );
            assert!(!pane.is_focused(window));
        })
    });
}
