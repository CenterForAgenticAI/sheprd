use super::*;

/// What a config file without a `[notifications]` table resolves to.
fn file_defaults() -> NotificationConfig {
    NotificationConfig {
        system: true,
        ..NotificationConfig::default()
    }
}

#[test]
fn notifications_are_sheprds_own_and_go_to_the_os_by_default() -> anyhow::Result<()> {
    for text in ["", "[notifications]", DEFAULT_CONFIG] {
        assert_eq!(
            Config::parse(text)?.notifications,
            file_defaults(),
            "{text}"
        );
    }
    // A window before any config is read stays quiet.
    assert_eq!(
        Config::default().notifications.delivery(),
        NotificationDelivery::Off
    );
    for (text, delivery) in [
        ("delivery = 'off'", NotificationDelivery::Off),
        ("delivery = 'app'", NotificationDelivery::App),
        ("delivery = 'system'", NotificationDelivery::System),
        // Files from before `delivery`: `enabled = true` kept in-app toasts.
        ("enabled = true", NotificationDelivery::App),
        // `enabled = false` turned them off, absent Herdr's `system`.
        ("enabled = false", NotificationDelivery::Off),
        (
            "enabled = true\ndelivery = 'off'",
            NotificationDelivery::Off,
        ),
    ] {
        let config = Config::parse(&format!("[notifications]\n{text}"))?;
        assert_eq!(config.notifications.delivery(), delivery, "{text}");
    }
    assert!(Config::parse("[notifications]\ndelivery = 'terminal'").is_err());
    Ok(())
}

#[test]
fn the_daemon_runs_unless_turned_off_or_notices_stay_in_the_app() -> anyhow::Result<()> {
    assert!(Config::parse("")?.notifications.when_closed);
    let off = Config::parse("[notifications]\nwhen_closed = false")?;
    assert!(!off.notifications.when_closed);
    assert!(off.notification_overrides.delivery() == NotificationDelivery::System);
    assert!(!off.notification_overrides.background());
    assert!(
        !Config::parse("[notifications]\ndelivery = 'app'")?
            .notification_overrides
            .background()
    );
    assert!(Config::parse("")?.notification_overrides.background());
    Ok(())
}

/// Herdr's shared delivery decides only for a Sheprd config from before
/// `[notifications] delivery`, so an opt-out there stays one; its delay and
/// corner never reach the app.
#[test]
fn herdrs_shared_delivery_decides_only_before_sheprds_own() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let path = temp.0.join("config-gpui.toml");
    let daemon = temp.0.join("config.toml");
    fs::write(
        &daemon,
        "[ui.toast]\ndelivery = 'off'\ndelay_seconds = 9\n[ui.toast.herdr]\nposition = 'top-left'\n",
    )?;
    for config in [
        Config::load_startup_path(&path, &daemon)?,
        Config::load_path(&path, &daemon)?,
    ] {
        assert_eq!(
            config.notifications,
            NotificationConfig {
                system: false,
                ..file_defaults()
            }
        );
    }
    fs::write(
        path.with_extension("local.toml"),
        "[notifications]\ndelivery = 'app'\ndelay_seconds = 4\nposition = 'top-right'\n",
    )?;
    let config = Config::load_path(&path, &daemon)?;
    assert_eq!(config.notifications.delivery(), NotificationDelivery::App);
    assert_eq!(config.notifications.delay_seconds, 4);
    assert_eq!(
        config.notifications.position,
        sheprd_client::protocol::ToastHerdrPosition::TopRight
    );
    Ok(())
}

#[test]
fn bell_defaults_to_attention_and_rejects_unknown_keys() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let gui = temp.0.join("config-gpui.toml");
    let local = gui.with_extension("local.toml");
    let daemon = temp.0.join("config.toml");
    fs::write(&gui, "")?;
    assert_eq!(
        Config::load_path(&gui, &daemon)?.bell,
        BellConfig {
            attention: true,
            sound: false
        }
    );
    fs::write(&local, "[bell]\nsound = true\n")?;
    assert_eq!(
        Config::load_path(&gui, &daemon)?.bell,
        BellConfig {
            attention: true,
            sound: true
        }
    );
    fs::write(&local, "[bell]\nattention = false\n")?;
    assert!(!Config::load_path(&gui, &daemon)?.bell.attention);
    fs::write(&local, "[bell]\nvisual = true\n")?;
    assert!(Config::load_path(&gui, &daemon).is_err());
    Ok(())
}

/// The daemon's own answer is the starting point, each GUI key overrides
/// it alone, and the file this GUI writes for a new user pins neither.
#[test]
fn clipboard_toast_layers_the_daemon_config_under_the_gui_config() -> anyhow::Result<()> {
    use ClipboardToastPosition::*;
    let temp = TempDirectory::new()?;
    let gui = temp.0.join("config-gpui.toml");
    let local = gui.with_extension("local.toml");
    let daemon = temp.0.join("config.toml");

    // No files at all: herdr's defaults, so both clients agree.
    fs::write(&gui, "")?;
    let load = |daemon: &Path| Config::load_path(&gui, daemon);
    assert_eq!(
        load(&daemon)?.clipboard_toast,
        ClipboardToast {
            enabled: true,
            position: BottomCenter
        }
    );

    // The daemon config alone decides when the GUI config is silent.
    fs::write(
        &daemon,
        "onboarding = false\n[ui]\nstatus_indicators = \"dots\"\n[ui.toast.clipboard]\nenabled = false\nposition = \"top-right\"\n",
    )?;
    assert_eq!(
        load(&daemon)?.clipboard_toast,
        ClipboardToast {
            enabled: false,
            position: TopRight
        }
    );

    // Each GUI key overrides on its own, leaving the other one alone.
    for (text, expected) in [
        (
            "[clipboard_toast]\nenabled = true",
            ClipboardToast {
                enabled: true,
                position: TopRight,
            },
        ),
        (
            "[clipboard_toast]\nposition = \"bottom-left\"",
            ClipboardToast {
                enabled: false,
                position: BottomLeft,
            },
        ),
        (
            "[clipboard_toast]\nenabled = true\nposition = \"top-center\"",
            ClipboardToast {
                enabled: true,
                position: TopCenter,
            },
        ),
        (
            "[clipboard_toast]",
            ClipboardToast {
                enabled: false,
                position: TopRight,
            },
        ),
    ] {
        fs::write(&local, text)?;
        assert_eq!(load(&daemon)?.clipboard_toast, expected, "{text}");
    }

    // A daemon config the GUI cannot use leaves herdr's defaults standing:
    // it belongs to another program and may hold anything.
    fs::write(&local, "")?;
    for text in [
        "not toml",
        "[ui.toast.clipboard]\nenabled = \"yes\"\nposition = 3",
        "[ui.toast.clipboard]\nposition = \"middle\"",
        "[ui.toast]\nclipboard = 7",
        "[ui]\ntoast = false",
        "",
    ] {
        fs::write(&daemon, text)?;
        assert_eq!(
            load(&daemon)?.clipboard_toast,
            ClipboardToast::default(),
            "{text}"
        );
    }
    fs::remove_file(&daemon)?;
    assert_eq!(load(&daemon)?.clipboard_toast, ClipboardToast::default());
    assert_eq!(
        load(&temp.0)?.clipboard_toast,
        ClipboardToast::default(),
        "a directory is not a config"
    );

    // Oversized files are skipped rather than parsed on every config load.
    let mut oversized = "[ui.toast.clipboard]\nenabled = false\n".to_owned();
    oversized.push_str(&"# pad\n".repeat(MAX_DAEMON_CONFIG_BYTES as usize / 6));
    assert!(oversized.len() as u64 > MAX_DAEMON_CONFIG_BYTES);
    fs::write(&daemon, &oversized)?;
    assert_eq!(load(&daemon)?.clipboard_toast, ClipboardToast::default());

    // The file written for a new user must not pin either key, or the
    // daemon config could never reach a GUI that has run once.
    assert_eq!(
        ClipboardToastSettings::default().resolve(ClipboardToast {
            enabled: false,
            position: TopLeft
        }),
        ClipboardToast {
            enabled: false,
            position: TopLeft
        }
    );
    fs::write(&gui, DEFAULT_CONFIG)?;
    fs::write(
        &daemon,
        "[ui.toast.clipboard]\nenabled = false\nposition = \"top-left\"\n",
    )?;
    assert_eq!(
        load(&daemon)?.clipboard_toast,
        ClipboardToast {
            enabled: false,
            position: TopLeft
        }
    );
    Ok(())
}

#[test]
fn clipboard_toast_keys_are_strict() {
    for text in [
        "[clipboard_toast]\nenabled = 1",
        "[clipboard_toast]\nenabled = \"true\"",
        "[clipboard_toast]\nposition = \"middle\"",
        "[clipboard_toast]\nposition = \"BottomCenter\"",
        "[clipboard_toast]\nposition = 1",
        "clipboard_toast = true",
    ] {
        assert!(Config::parse(text).is_err(), "{text}");
    }
}

#[test]
fn notification_settings_defaults_bounds_corners_and_strict_types() -> anyhow::Result<()> {
    use sheprd_client::protocol::ToastHerdrPosition;
    use std::error::Error as _;
    for delay in [0, 1, 3600] {
        for (name, position) in [
            ("top-left", ToastHerdrPosition::TopLeft),
            ("top-right", ToastHerdrPosition::TopRight),
            ("bottom-left", ToastHerdrPosition::BottomLeft),
            ("bottom-right", ToastHerdrPosition::BottomRight),
        ] {
            let config = Config::parse(&format!(
                "[notifications]\nenabled=true\ndelay_seconds={delay}\nposition=\"{name}\"\n[layout]\nsidebar_gap=16\n[terminal]\nsize=18"
            ))?;
            assert_eq!(config.terminal_padding.x.start(), 16.);
            assert_eq!(config.terminal.size, 18.);
            assert_eq!(
                config.notifications,
                NotificationConfig {
                    enabled: true,
                    system: false,
                    delay_seconds: delay,
                    position,
                    finished: true,
                    quiet_hours: None,
                    when_closed: true,
                }
            );
        }
    }
    for field in [
        "enabled=1",
        "enabled=\"true\"",
        "delay_seconds=-1",
        "delay_seconds=3601",
        "delay_seconds=1.5",
        "delay_seconds=\"1\"",
        "position=\"center\"",
    ] {
        let error = Config::parse(&format!("[notifications]\n{field}"))
            .err()
            .ok_or_else(|| anyhow::anyhow!("accepted {field}"))?;
        assert!(matches!(error, crate::Error::Toml(_)), "{field}: {error:?}");
        assert!(error.source().is_some());
    }
    // Delivery is `delivery`; a `system` key is unknown and changes nothing.
    assert_eq!(
        Config::parse("[notifications]\nsystem=false")?
            .notifications
            .delivery(),
        NotificationDelivery::System
    );
    Ok(())
}
