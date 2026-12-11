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
fn parses_appearance_contrast_u32_values() {
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from(0_u32)),
        Some(SettingUpdate::Appearance(false))
    );
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from(1_u32)),
        Some(SettingUpdate::Appearance(true))
    );
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from(2_u32)),
        Some(SettingUpdate::Appearance(false))
    );
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from(u32::MAX)),
        Some(SettingUpdate::Appearance(false))
    );
    // Portal v1 `Read` double-wraps its reply variant.
    let nested = Value::Value(Box::new(Value::from(1_u32)));
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &nested),
        Some(SettingUpdate::Appearance(true))
    );
    // Wrong types are ignored.
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from(true)),
        None
    );
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from("1")),
        None
    );
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &Value::from(1_i32)),
        None
    );
}

#[test]
fn parses_gnome_high_contrast_bool_fallback_values() {
    assert_eq!(
        parse_setting_value(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, &Value::from(true)),
        Some(SettingUpdate::GnomeFallback(true))
    );
    assert_eq!(
        parse_setting_value(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, &Value::from(false)),
        Some(SettingUpdate::GnomeFallback(false))
    );
    // Portal v1 `Read` double-wraps its reply variant.
    let nested = Value::Value(Box::new(Value::from(true)));
    assert_eq!(
        parse_setting_value(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, &nested),
        Some(SettingUpdate::GnomeFallback(true))
    );
    // Wrong types are ignored.
    assert_eq!(
        parse_setting_value(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, &Value::from(1_u32)),
        None
    );
    assert_eq!(
        parse_setting_value(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, &Value::from("true")),
        None
    );
}

#[test]
fn rejects_excessively_nested_variants() {
    let mut value = Value::from(1_u32);
    for _ in 0..=MAX_VARIANT_DEPTH {
        value = Value::Value(Box::new(value));
    }
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, APPEARANCE_KEY, &value),
        None
    );
}

#[test]
fn ignores_unrelated_portal_settings() {
    assert_eq!(
        parse_setting_value(APPEARANCE_NAMESPACE, "color-scheme", &Value::from(1_u32)),
        None
    );
    assert_eq!(
        parse_setting_value(GNOME_A11Y_NAMESPACE, "gtk-theme", &Value::from(true)),
        None
    );
}

#[test]
fn parses_setting_changed_signals_and_drives_live_transitions() {
    let mut state = PortalContrast::default();

    let fallback_on = setting_changed(&(GNOME_A11Y_NAMESPACE, GNOME_A11Y_KEY, Value::from(true)));
    let Some(update) = parse_signal(&fallback_on) else {
        panic!("expected GNOME fallback update");
    };
    assert_eq!(update, SettingUpdate::GnomeFallback(true));
    assert_eq!(state.apply(update), Some(true));

    let appearance_off =
        setting_changed(&(APPEARANCE_NAMESPACE, APPEARANCE_KEY, Value::from(0_u32)));
    let Some(update) = parse_signal(&appearance_off) else {
        panic!("expected appearance update");
    };
    assert_eq!(update, SettingUpdate::Appearance(false));
    assert_eq!(state.apply(update), Some(false));

    let appearance_on =
        setting_changed(&(APPEARANCE_NAMESPACE, APPEARANCE_KEY, Value::from(1_u32)));
    let Some(update) = parse_signal(&appearance_on) else {
        panic!("expected appearance update");
    };
    assert_eq!(update, SettingUpdate::Appearance(true));
    assert_eq!(state.apply(update), Some(true));

    let other = setting_changed(&(APPEARANCE_NAMESPACE, "color-scheme", Value::from(1_u32)));
    assert_eq!(parse_signal(&other), None);

    let malformed = setting_changed(&(APPEARANCE_NAMESPACE,));
    assert_eq!(parse_signal(&malformed), None);
}

#[test]
fn defaults_to_false_without_blocking() {
    assert!(!high_contrast());
}

#[test]
fn atomic_flag_reports_only_actual_state_changes() {
    let flag = AtomicBool::new(false);
    assert!(!store_high_contrast(&flag, false));
    assert!(!flag.load(Ordering::Acquire));

    assert!(store_high_contrast(&flag, true));
    assert!(flag.load(Ordering::Acquire));

    assert!(!store_high_contrast(&flag, true));
    assert!(flag.load(Ordering::Acquire));

    assert!(store_high_contrast(&flag, false));
    assert!(!flag.load(Ordering::Acquire));
}

#[test]
fn classifies_dbus_fallback_and_unavailable_errors() {
    let unknown = zbus::Error::FDO(Box::new(zbus::fdo::Error::UnknownMethod(
        "no ReadOne".into(),
    )));
    assert!(is_unknown_method(&unknown));
    assert!(!is_service_missing(&unknown));

    let missing = zbus::Error::FDO(Box::new(zbus::fdo::Error::ServiceUnknown(
        "no portal".into(),
    )));
    assert!(is_service_missing(&missing));
    assert!(!is_unknown_method(&missing));

    let no_owner = zbus::Error::FDO(Box::new(zbus::fdo::Error::NameHasNoOwner(
        "no portal".into(),
    )));
    assert!(is_service_missing(&no_owner));
}
