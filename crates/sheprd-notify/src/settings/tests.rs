use super::*;
use crate::News;

fn settings(text: &str) -> Settings {
    Config::parse(text).unwrap().notifications
}

#[test]
fn notices_go_to_the_os_unless_the_file_says_otherwise() {
    assert_eq!(settings("").delivery(), Delivery::System);
    assert_eq!(
        settings("[notifications]\ndelivery = \"app\"").delivery(),
        Delivery::App
    );
    assert_eq!(
        settings("[notifications]\ndelivery = \"off\"").delivery(),
        Delivery::Off
    );
    // A file from before `delivery` that asked for in-app toasts keeps them.
    assert_eq!(
        settings("[notifications]\nenabled = true").delivery(),
        Delivery::App
    );
    // `enabled = false` turned notices off, unless Herdr sent them to the OS.
    assert_eq!(
        settings("[notifications]\nenabled = false").delivery(),
        Delivery::Off
    );
    assert_eq!(
        settings("[notifications]\nenabled = false")
            .with_legacy(Some(Delivery::System))
            .delivery(),
        Delivery::System
    );
    // `delivery` wins over the older key.
    assert_eq!(
        settings("[notifications]\nenabled = true\ndelivery = \"system\"").delivery(),
        Delivery::System
    );
}

#[test]
fn the_daemon_runs_for_os_delivery_unless_turned_off() {
    assert!(settings("").background());
    assert!(!settings("[notifications]\nwhen_closed = false").background());
    assert!(!settings("[notifications]\ndelivery = \"app\"").background());
}

#[test]
fn finished_turns_can_be_kept_quiet_on_their_own() {
    let quiet = settings("[notifications]\nfinished = false");
    assert!(quiet.tells(News::NeedsYou));
    assert!(!quiet.tells(News::Finished));
    assert!(settings("").tells(News::Finished));
    assert!(!settings("[notifications]\ndelivery = \"app\"").tells(News::NeedsYou));
}

#[test]
fn the_delay_is_bounded() {
    assert_eq!(settings("").delay(), std::time::Duration::from_secs(1));
    assert_eq!(
        settings("[notifications]\ndelay_seconds = 30").delay(),
        std::time::Duration::from_secs(30)
    );
    assert!(Config::parse("[notifications]\ndelay_seconds = 3601").is_err());
}

#[test]
fn the_rest_of_the_file_is_not_this_readers_business() {
    let config = Config::parse(
        "language = \"ja\"\nsome_future_key = 1\n[theme]\nname = \"x\"\n[notifications]\nfinished = false",
    )
    .unwrap();
    assert!(!config.notifications.finished());
    assert!(config.language.is_some());
}

#[test]
fn the_overrides_file_comes_before_the_main_one() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        Config::load(dir.path(), &dir.path().join("herdr.toml")).unwrap(),
        Config::default()
    );
    fs::write(dir.path().join(FILE), "[notifications]\ndelivery = \"off\"").unwrap();
    assert_eq!(
        Config::load(dir.path(), &dir.path().join("herdr.toml"))
            .unwrap()
            .notifications
            .delivery(),
        Delivery::Off
    );
    fs::write(
        dir.path().join(LOCAL_FILE),
        "[notifications]\ndelivery = \"app\"",
    )
    .unwrap();
    assert_eq!(
        Config::load(dir.path(), &dir.path().join("herdr.toml"))
            .unwrap()
            .notifications
            .delivery(),
        Delivery::App
    );
    // A main file Sheprd manages says nothing of the user's choices.
    fs::remove_file(dir.path().join(LOCAL_FILE)).unwrap();
    fs::write(
        dir.path().join(FILE),
        format!("{MANAGED_HEADER}\n[notifications]\ndelivery = \"off\""),
    )
    .unwrap();
    assert_eq!(
        Config::load(dir.path(), &dir.path().join("herdr.toml")).unwrap(),
        Config::default()
    );
}

#[test]
fn quiet_hours_may_cross_midnight() {
    let night = QuietHours::parse("22:00-08:00").unwrap();
    assert!(night.holds(23 * 60));
    assert!(night.holds(7 * 60 + 59));
    assert!(!night.holds(8 * 60));
    assert_eq!(night.to_string(), "22:00-08:00");
    assert_eq!(QuietHours::at_hours(22, 8), night);
    assert!(QuietHours::parse("25:00-08:00").is_none());
}

#[test]
fn a_setup_from_before_delivery_keeps_what_herdr_chose() {
    let legacy = |text: &str| legacy_delivery(&text.parse::<toml::Table>().unwrap());
    assert_eq!(
        legacy("[ui.toast]\ndelivery = 'system'"),
        Some(Delivery::System)
    );
    assert_eq!(
        legacy("[ui.toast]\ndelivery = 'herdr'"),
        Some(Delivery::App)
    );
    assert_eq!(legacy("[ui.toast]\ndelivery = 'off'"), Some(Delivery::Off));
    assert_eq!(
        legacy("[ui.toast]\ndelivery = 'terminal'"),
        Some(Delivery::Off)
    );
    assert_eq!(legacy("[ui.toast]\nenabled = true"), Some(Delivery::App));
    assert_eq!(legacy("[ui]\nfuture = 1"), None);
    // An opt-out in Herdr's config stays one; Sheprd's own key wins.
    assert_eq!(
        settings("").with_legacy(Some(Delivery::Off)).delivery(),
        Delivery::Off
    );
    assert_eq!(
        settings("[notifications]\ndelivery = 'system'")
            .with_legacy(Some(Delivery::Off))
            .delivery(),
        Delivery::System
    );
    let dir = tempfile::tempdir().unwrap();
    let herdr = dir.path().join("herdr.toml");
    fs::write(&herdr, "[ui.toast]\ndelivery = 'off'").unwrap();
    assert_eq!(
        Config::load(dir.path(), &herdr)
            .unwrap()
            .notifications
            .delivery(),
        Delivery::Off
    );
}

#[test]
fn keeping_the_app_running_needs_the_service_without_notifications() {
    let off = Config::parse("keep_running = false\n[notifications]\ndelivery = 'off'").unwrap();
    assert!(!off.keep_running() && !off.wants_service());
    // On unless turned off, except on Windows, where nothing starts the app.
    let kept = Config::parse("[notifications]\ndelivery = 'off'").unwrap();
    assert_eq!(kept.keep_running(), cfg!(not(windows)));
    assert_eq!(kept.wants_service(), cfg!(not(windows)));
    assert_eq!(Config::default().keep_running(), cfg!(not(windows)));
    assert!(!kept.notifications.background());
}
