use super::*;

fn has_take_tour(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| {
        view.menu
            .palette
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|entry| matches!(entry.action, Action::Native(Command::TakeTour)))
    })
}

/// Take the Tour stays out of the palette until enabled under Settings > Labs.
#[gpui::test]
fn take_the_tour_is_offered_only_when_enabled_in_labs(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let offered = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.open_palette(Filter::All, window, cx))
        });
        let shown = has_take_tour(view, cx);
        cx.update(|window, cx| view.update(cx, |view, cx| view.dismiss_menu(window, cx)));
        shown
    };
    assert!(!offered(&view, cx));
    view.update(cx, |view, _| view.config.features.onboarding_tour = true);
    assert!(offered(&view, cx));
}

/// Toggling `onboarding_tour` refreshes an already-open palette in place.
#[gpui::test]
fn refreshing_an_open_palette_follows_the_labs_flag(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.open_palette(Filter::All, window, cx));
    });
    assert!(!has_take_tour(&view, cx));

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.onboarding_tour = true;
            view.refresh_palette(window, cx);
        });
    });
    assert!(has_take_tour(&view, cx));

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.onboarding_tour = false;
            view.refresh_palette(window, cx);
        });
    });
    assert!(!has_take_tour(&view, cx));
}
