use super::portal::{PortalMotion, SettingUpdate, kde_factor_str};

#[test]
fn portal_motion_combines_gnome_and_kde_transitions() {
    let mut state = PortalMotion::default();
    assert!(!state.reduced());

    // GNOME turns animations off => reduced motion turns on.
    assert_eq!(state.apply(SettingUpdate::Gnome(true)), Some(true));
    assert!(state.reduced());
    // Duplicate update reports no transition.
    assert_eq!(state.apply(SettingUpdate::Gnome(true)), None);

    // KDE also turns animations off => already reduced, no transition.
    assert_eq!(state.apply(SettingUpdate::Kde(true)), None);
    assert!(state.reduced());

    // GNOME re-enables animations while KDE still asks for reduced motion.
    assert_eq!(state.apply(SettingUpdate::Gnome(false)), None);
    assert!(state.reduced());

    // KDE re-enables animations => reduced motion turns off.
    assert_eq!(state.apply(SettingUpdate::Kde(false)), Some(false));
    assert!(!state.reduced());

    // KDE alone triggers reduced motion.
    assert_eq!(state.apply(SettingUpdate::Kde(true)), Some(true));
    assert!(state.reduced());
}

#[test]
fn kde_factor_strings_parse_zero_as_reduced() {
    assert_eq!(kde_factor_str("0"), Some(true));
    assert_eq!(kde_factor_str("0.0"), Some(true));
    assert_eq!(kde_factor_str(" -0.0 \n"), Some(true));
    assert_eq!(kde_factor_str("0.5"), Some(false));
    assert_eq!(kde_factor_str("1"), Some(false));
    assert_eq!(kde_factor_str("1.0"), Some(false));
    assert_eq!(kde_factor_str(""), None);
    assert_eq!(kde_factor_str("NaN"), None);
    assert_eq!(kde_factor_str("inf"), None);
    assert_eq!(kde_factor_str("off"), None);
}

#[cfg(target_os = "linux")]
mod linux_portal {
    use super::super::linux::{
        GNOME_KEY, GNOME_NAMESPACE, KDE_KEY, KDE_NAMESPACE, parse_setting_value, parse_signal,
    };
    use super::*;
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
    fn parses_gnome_enable_animations_values() {
        assert_eq!(
            parse_setting_value(GNOME_NAMESPACE, GNOME_KEY, &Value::from(false)),
            Some(SettingUpdate::Gnome(true))
        );
        assert_eq!(
            parse_setting_value(GNOME_NAMESPACE, GNOME_KEY, &Value::from(true)),
            Some(SettingUpdate::Gnome(false))
        );
        // Portal v1 `Read` double-wraps its reply variant.
        let nested = Value::Value(Box::new(Value::from(false)));
        assert_eq!(
            parse_setting_value(GNOME_NAMESPACE, GNOME_KEY, &nested),
            Some(SettingUpdate::Gnome(true))
        );
        assert_eq!(
            parse_setting_value(GNOME_NAMESPACE, GNOME_KEY, &Value::from("false")),
            None
        );
    }

    #[test]
    fn parses_kde_animation_duration_factor_values() {
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from("0")),
            Some(SettingUpdate::Kde(true))
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from("1.0")),
            Some(SettingUpdate::Kde(false))
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from(0.0_f64)),
            Some(SettingUpdate::Kde(true))
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from(0.5_f64)),
            Some(SettingUpdate::Kde(false))
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from(f64::NAN)),
            None
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from(0_i32)),
            Some(SettingUpdate::Kde(true))
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from(1_u32)),
            Some(SettingUpdate::Kde(false))
        );
        let nested = Value::Value(Box::new(Value::from("0.0")));
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &nested),
            Some(SettingUpdate::Kde(true))
        );
        assert_eq!(
            parse_setting_value(KDE_NAMESPACE, KDE_KEY, &Value::from(false)),
            None
        );
    }

    #[test]
    fn ignores_unrelated_portal_settings() {
        assert_eq!(
            parse_setting_value(
                "org.freedesktop.appearance",
                "color-scheme",
                &Value::from(1_u32)
            ),
            None
        );
        assert_eq!(
            parse_setting_value(GNOME_NAMESPACE, "font-name", &Value::from(false)),
            None
        );
    }

    #[test]
    fn parses_setting_changed_signals() {
        let gnome = setting_changed(&(GNOME_NAMESPACE, GNOME_KEY, Value::from(false)));
        assert_eq!(parse_signal(&gnome), Some(SettingUpdate::Gnome(true)));

        let kde = setting_changed(&(KDE_NAMESPACE, KDE_KEY, Value::from("0")));
        assert_eq!(parse_signal(&kde), Some(SettingUpdate::Kde(true)));

        let other = setting_changed(&(
            "org.freedesktop.appearance",
            "color-scheme",
            Value::from(2_u32),
        ));
        assert_eq!(parse_signal(&other), None);

        let malformed = setting_changed(&(GNOME_NAMESPACE,));
        assert_eq!(parse_signal(&malformed), None);
    }
}
