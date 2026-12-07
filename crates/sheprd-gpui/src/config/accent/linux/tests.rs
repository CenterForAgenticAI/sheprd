use super::{AccentCache, apply_system_accent, pack_rgb};
use crate::config::{Accent, Config, Theme};

#[test]
fn packs_valid_rgb_triples() {
    assert_eq!(pack_rgb(0.0, 0.0, 0.0), Some(0x000000));
    assert_eq!(pack_rgb(-0.0, 0.0, -0.0), Some(0x000000));
    assert_eq!(pack_rgb(1.0, 1.0, 1.0), Some(0xffffff));
    assert_eq!(pack_rgb(1.0, 0.0, 0.0), Some(0xff0000));
    assert_eq!(pack_rgb(0.0, 1.0, 0.0), Some(0x00ff00));
    assert_eq!(pack_rgb(0.0, 0.0, 1.0), Some(0x0000ff));
    assert_eq!(pack_rgb(0.5, 0.5, 0.5), Some(0x808080));
    // GNOME Adwaita blue (#3584e4)
    assert_eq!(
        pack_rgb(53.0 / 255.0, 132.0 / 255.0, 228.0 / 255.0),
        Some(0x3584e4)
    );
    // Windows default blue (#0078d4)
    assert_eq!(pack_rgb(0.0, 120.0 / 255.0, 212.0 / 255.0), Some(0x0078d4));
}

#[test]
fn rejects_out_of_range_and_non_finite_rgb_components() {
    // Common portal sentinel for "no accent color preference".
    assert_eq!(pack_rgb(-1.0, -1.0, -1.0), None);
    assert_eq!(pack_rgb(-0.0001, 0.5, 0.5), None);
    assert_eq!(pack_rgb(0.5, -0.0001, 0.5), None);
    assert_eq!(pack_rgb(0.5, 0.5, -0.0001), None);
    assert_eq!(pack_rgb(1.0001, 0.5, 0.5), None);
    assert_eq!(pack_rgb(0.5, 1.0001, 0.5), None);
    assert_eq!(pack_rgb(0.5, 0.5, 1.0001), None);
    assert_eq!(pack_rgb(f64::NAN, 0.5, 0.5), None);
    assert_eq!(pack_rgb(0.5, f64::NAN, 0.5), None);
    assert_eq!(pack_rgb(0.5, 0.5, f64::NAN), None);
    assert_eq!(pack_rgb(f64::INFINITY, 0.5, 0.5), None);
    assert_eq!(pack_rgb(0.5, f64::NEG_INFINITY, 0.5), None);
    assert_eq!(pack_rgb(0.5, 0.5, f64::INFINITY), None);
}

#[test]
fn cache_tracks_transitions_and_masks_alpha_bits() {
    let cache = AccentCache::new();
    assert_eq!(cache.get(), None);
    assert!(!cache.set(None));

    assert!(cache.set(Some(0x3584e4)));
    assert_eq!(cache.get(), Some(0x3584e4));
    assert!(!cache.set(Some(0x3584e4)));

    // Pure black is a valid color and must not collide with the unset sentinel.
    assert!(cache.set(Some(0x000000)));
    assert_eq!(cache.get(), Some(0x000000));

    // Stray upper bits are masked off so no alpha byte ever leaks.
    assert!(cache.set(Some(0xff35_84e4)));
    assert_eq!(cache.get(), Some(0x3584e4));

    assert!(cache.set(None));
    assert_eq!(cache.get(), None);
    assert!(!cache.set(None));
}

#[gpui::test]
fn apply_system_accent_updates_appearance_only_when_system_accent_is_enabled(
    cx: &mut gpui::TestAppContext,
) {
    let system_config = Config {
        accent: Accent::System,
        ..Config::default()
    };
    let base_theme = Theme {
        accent: Some(0x7aa2f7),
        ..Theme::default()
    };

    let window = cx.add_window(crate::sidebar::layout_tests::fixture_window);
    cx.update(|cx| {
        cx.set_global(crate::app::InitialAppearance {
            config: system_config.clone(),
            theme: base_theme.clone(),
            error: None,
        });
        crate::log_window::set_appearance(&system_config, &base_theme, cx);
        window
            .update(cx, |view, _, _| {
                view.config.accent = Accent::System;
                view.theme = base_theme.clone();
            })
            .unwrap_or_else(|error| panic!("window update failed: {error}"));

        apply_system_accent(Some(0x3584e4), cx);

        let initial = cx.global::<crate::app::InitialAppearance>();
        assert_eq!(initial.theme.system_accent, Some(0x3584e4));
        assert_eq!(initial.theme.primary(), 0x3584e4);
        let log = cx.global::<crate::log_window::Appearance>();
        assert_eq!(log.theme.system_accent, Some(0x3584e4));
        assert_eq!(log.theme.primary(), 0x3584e4);
        window
            .read_with(cx, |view, _| {
                assert_eq!(view.theme.system_accent, Some(0x3584e4));
                assert_eq!(view.theme.primary(), 0x3584e4);
            })
            .unwrap_or_else(|error| panic!("window read failed: {error}"));

        // Clearing the accent restores fallback to the theme's own accent.
        apply_system_accent(None, cx);

        let initial = cx.global::<crate::app::InitialAppearance>();
        assert_eq!(initial.theme.system_accent, None);
        assert_eq!(initial.theme.primary(), 0x7aa2f7);
        let log = cx.global::<crate::log_window::Appearance>();
        assert_eq!(log.theme.system_accent, None);
        assert_eq!(log.theme.primary(), 0x7aa2f7);
        window
            .read_with(cx, |view, _| {
                assert_eq!(view.theme.system_accent, None);
                assert_eq!(view.theme.primary(), 0x7aa2f7);
            })
            .unwrap_or_else(|error| panic!("window read failed: {error}"));
    });

    let theme_config = Config {
        accent: Accent::Theme,
        ..Config::default()
    };
    cx.update(|cx| {
        cx.set_global(crate::app::InitialAppearance {
            config: theme_config.clone(),
            theme: base_theme.clone(),
            error: None,
        });
        crate::log_window::set_appearance(&theme_config, &base_theme, cx);
        window
            .update(cx, |view, _, _| {
                view.config.accent = Accent::Theme;
                view.theme = base_theme.clone();
            })
            .unwrap_or_else(|error| panic!("window update failed: {error}"));

        apply_system_accent(Some(0x3584e4), cx);

        let initial = cx.global::<crate::app::InitialAppearance>();
        assert_eq!(initial.theme.system_accent, None);
        assert_eq!(initial.theme.primary(), 0x7aa2f7);
        let log = cx.global::<crate::log_window::Appearance>();
        assert_eq!(log.theme.system_accent, None);
        window
            .read_with(cx, |view, _| {
                assert_eq!(view.theme.system_accent, None);
                assert_eq!(view.theme.primary(), 0x7aa2f7);
            })
            .unwrap_or_else(|error| panic!("window read failed: {error}"));
    });
}

#[gpui::test]
fn closing_theme_picker_preserves_live_system_accent_updates(cx: &mut gpui::TestAppContext) {
    let base_theme = Theme {
        accent: Some(0x7aa2f7),
        ..Theme::default()
    };
    let initial_theme = base_theme.clone().with_accent(Some(0x112233));
    let system_config = Config {
        accent: Accent::System,
        ..Config::default()
    };
    let window = cx.add_window(crate::sidebar::layout_tests::fixture_window);

    cx.update(|cx| {
        cx.set_global(crate::app::InitialAppearance {
            config: system_config.clone(),
            theme: initial_theme.clone(),
            error: None,
        });
        crate::log_window::set_appearance(&system_config, &initial_theme, cx);
        window
            .update(cx, |view, window, cx| {
                view.config.accent = Accent::System;
                view.theme = initial_theme.clone();
                view.open_theme_picker(window, cx);
            })
            .unwrap_or_else(|error| panic!("open theme picker failed: {error}"));

        // Live desktop accent update arrives while the picker is open.
        apply_system_accent(Some(0x3584e4), cx);

        // Cancelling the picker must restore the theme with the new accent, not
        // the stale baseline saved when the picker opened.
        window
            .update(cx, |view, _, cx| {
                assert!(view.cancel_theme_preview(cx));
                assert_eq!(view.theme.system_accent, Some(0x3584e4));
                assert_eq!(view.theme.primary(), 0x3584e4);
            })
            .unwrap_or_else(|error| panic!("cancel theme preview failed: {error}"));

        let log = cx.global::<crate::log_window::Appearance>();
        assert_eq!(log.theme.system_accent, Some(0x3584e4));
        assert_eq!(log.theme.primary(), 0x3584e4);
    });
}

#[cfg(target_os = "linux")]
mod linux_portal {
    use super::super::{
        accent,
        portal::{ACCENT_COLOR_KEY, APPEARANCE_NAMESPACE, parse_setting_value, parse_signal},
    };
    use oo7::zbus::{self, Message, zvariant::Value};

    fn setting_changed(body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Message {
        Message::signal(
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings", // i18n: data
            "SettingChanged",                  // i18n: data
        )
        .and_then(|builder| builder.build(body))
        .unwrap_or_else(|error| panic!("signal: {error}"))
    }

    #[test]
    fn parses_accent_color_struct_and_nested_read_v1_variant() {
        let blue = Value::from((53.0 / 255.0, 132.0 / 255.0, 228.0 / 255.0));
        assert_eq!(
            parse_setting_value(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY, &blue),
            Some(Some(0x3584e4))
        );

        // Portal v1 `Read` double-wraps its reply variant.
        let nested = Value::Value(Box::new(Value::from((1.0_f64, 0.0_f64, 0.5_f64))));
        assert_eq!(
            parse_setting_value(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY, &nested),
            Some(Some(0xff0080))
        );

        // Out-of-range or NaN `(ddd)` means unset preference (`Some(None)`).
        let unset = Value::from((-1.0_f64, -1.0_f64, -1.0_f64));
        assert_eq!(
            parse_setting_value(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY, &unset),
            Some(None)
        );
        let nan = Value::from((f64::NAN, 0.5_f64, 0.5_f64));
        assert_eq!(
            parse_setting_value(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY, &nan),
            Some(None)
        );

        // Malformed payloads are ignored (`None`).
        assert_eq!(
            parse_setting_value(
                APPEARANCE_NAMESPACE,
                ACCENT_COLOR_KEY,
                &Value::from((0.5_f64, 0.5_f64))
            ),
            None
        );
        assert_eq!(
            parse_setting_value(
                APPEARANCE_NAMESPACE,
                ACCENT_COLOR_KEY,
                &Value::from((0.5_f64, 0.5_f64, 0.5_f64, 1.0_f64))
            ),
            None
        );
        assert_eq!(
            parse_setting_value(APPEARANCE_NAMESPACE, ACCENT_COLOR_KEY, &Value::from("blue")),
            None
        );
        assert_eq!(
            parse_setting_value(
                APPEARANCE_NAMESPACE,
                ACCENT_COLOR_KEY,
                &Value::from(0x3584e4_u32)
            ),
            None
        );
    }

    #[test]
    fn ignores_unrelated_portal_settings() {
        let color = Value::from((0.2_f64, 0.4_f64, 0.8_f64));
        assert_eq!(
            parse_setting_value(APPEARANCE_NAMESPACE, "color-scheme", &color),
            None
        );
        assert_eq!(
            parse_setting_value("org.gnome.desktop.interface", ACCENT_COLOR_KEY, &color),
            None
        );
    }

    #[test]
    fn parses_setting_changed_signals() {
        let valid = setting_changed(&(
            APPEARANCE_NAMESPACE,
            ACCENT_COLOR_KEY,
            Value::from((53.0 / 255.0, 132.0 / 255.0, 228.0 / 255.0)),
        ));
        assert_eq!(parse_signal(&valid), Some(Some(0x3584e4)));

        let unset = setting_changed(&(
            APPEARANCE_NAMESPACE,
            ACCENT_COLOR_KEY,
            Value::from((-1.0_f64, -1.0_f64, -1.0_f64)),
        ));
        assert_eq!(parse_signal(&unset), Some(None));

        let other = setting_changed(&(APPEARANCE_NAMESPACE, "color-scheme", Value::from(1_u32)));
        assert_eq!(parse_signal(&other), None);

        let malformed = setting_changed(&(APPEARANCE_NAMESPACE,));
        assert_eq!(parse_signal(&malformed), None);
    }

    #[test]
    fn cached_accent_reads_or_is_absent() {
        assert!(accent().is_none_or(|color| color <= 0xff_ffff));
    }
}
