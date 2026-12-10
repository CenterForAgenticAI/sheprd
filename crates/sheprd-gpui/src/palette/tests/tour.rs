use super::*;

/// Take the Tour stays out of the palette until enabled under Settings > Labs.
#[gpui::test]
fn take_the_tour_is_offered_only_when_enabled_in_labs(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let offered = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_palette(Filter::All, window, cx);
                let has_tour = view
                    .menu
                    .palette
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .any(|entry| matches!(entry.action, Action::Native(Command::TakeTour)));
                view.dismiss_menu(window, cx);
                has_tour
            })
        })
    };
    assert!(!offered(&view, cx));
    view.update(cx, |view, _| view.config.features.onboarding_tour = true);
    assert!(offered(&view, cx));
}
