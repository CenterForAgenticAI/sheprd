use super::*;
use crate::{config::Theme, contrast::Contrast};

#[gpui::test]
fn dismissing_the_theme_picker_reloads_when_contrast_changed_while_open(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    let Some(nord) = Theme::builtin("Nord") else {
        panic!("missing built-in Nord theme");
    };
    let nord_high = nord.clone().with_contrast(Contrast::High);

    // Simulate a picker opened while contrast was Standard, then contrast
    // raised to High before the user dismissed the picker.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.theme = "Nord".into();
            view.config.contrast = Contrast::Standard;
            view.theme = nord.clone();
            view.open_theme_picker(window, cx);
            assert_eq!(view.menu.page, Some(crate::menu::Page::Themes));

            // Contrast changes while the picker owns the preview; reload_theme
            // skips while Page::Themes is open.
            view.config.contrast = Contrast::High;
            assert!(!view.reload_theme(cx));

            // Dismissing restores the stale baseline and triggers a reload.
            view.dismiss_menu(window, cx);
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.theme, nord_high);
        assert!(view.local_error.is_none());
    });

    // Simulate the reverse: picker opened while High, then contrast lowered to
    // Standard before dismissal.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_theme_picker(window, cx);
            view.config.contrast = Contrast::Standard;
            assert!(!view.reload_theme(cx));
            view.dismiss_menu(window, cx);
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.theme,
            nord.clone().with_contrast(Contrast::Standard.or_system())
        );
        assert!(view.local_error.is_none());
    });
}

#[gpui::test]
fn config_load_reloads_theme_when_loaded_contrast_is_stale(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
    let Some(nord) = Theme::builtin("Nord") else {
        panic!("missing built-in Nord theme");
    };
    let nord_high = nord.clone().with_contrast(Contrast::High);
    let stale_theme = nord.clone();
    view.update(cx, |view, cx| {
        view.load_gui_config_with(
            move || {
                Ok((
                    crate::config::Config {
                        theme: "Nord".into(),
                        contrast: Contrast::High,
                        ..Default::default()
                    },
                    stale_theme,
                ))
            },
            cx,
        );
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.theme, nord_high);
        assert!(view.local_error.is_none());
    });
}
