#![allow(clippy::unwrap_used)]

use super::*;
use std::error::Error as _;
use std::os::unix::{ffi::OsStrExt, fs::symlink};

#[test]
fn missing_config_root_and_autostart_dir_read_off_and_remove_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let missing_root = dir.path().join("nonexistent-xdg");

    assert_eq!(state_in(&missing_root).unwrap(), State::Off);
    set_in(&missing_root, None).unwrap();
    assert!(
        !missing_root.exists(),
        "removing a missing entry must not create directories"
    );
}

#[test]
fn enable_creates_missing_dirs_writes_valid_entry_and_disable_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let xdg = dir.path().join("nested/xdg-config");
    let autostart = xdg.join(AUTOSTART_DIR);
    let entry = autostart.join(DESKTOP_ENTRY);
    let exe = Path::new("/usr/local/bin/sheprd");

    set_in(&xdg, Some(exe)).unwrap();
    assert_eq!(state_in(&xdg).unwrap(), State::On);

    let contents = fs::read_to_string(&entry).unwrap();
    assert_eq!(
        contents,
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Sheprd\n\
         Exec=/usr/local/bin/sheprd\n\
         Icon=sheprd\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    );

    // No leftover temp files in the autostart directory.
    let entries: Vec<_> = fs::read_dir(&autostart)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![OsString::from(DESKTOP_ENTRY)]);

    // Another app's desktop entry in the same directory stays untouched.
    let sibling = autostart.join("other.desktop");
    fs::write(&sibling, "[Desktop Entry]\nType=Application\n").unwrap();

    // Updating to a path with spaces overwrites atomically.
    let spaced_exe = Path::new("/opt/My Apps/sheprd");
    set_in(&xdg, Some(spaced_exe)).unwrap();
    assert_eq!(state_in(&xdg).unwrap(), State::On);
    let updated = fs::read_to_string(&entry).unwrap();
    assert!(updated.contains("Exec=\"/opt/My Apps/sheprd\"\n"));

    // Turning off removes only our entry and keeps the directory and sibling.
    set_in(&xdg, None).unwrap();
    assert_eq!(state_in(&xdg).unwrap(), State::Off);
    assert!(!entry.exists());
    assert!(sibling.is_file());

    // A second remove is a no-op.
    set_in(&xdg, None).unwrap();
}

#[test]
fn exec_quoting_escapes_spaces_metacharacters_and_percent_signs() {
    assert_eq!(quote_exec_arg("/usr/bin/sheprd"), "/usr/bin/sheprd");
    assert_eq!(
        quote_exec_arg("/opt/My Apps/sheprd"),
        r#""/opt/My Apps/sheprd""#
    );
    assert_eq!(
        quote_exec_arg(r#"/opt/a"b/sheprd"#),
        r#""/opt/a\\"b/sheprd""#
    );
    assert_eq!(
        quote_exec_arg("/opt/a$HOME/sheprd"),
        r#""/opt/a\\$HOME/sheprd""#
    );
    assert_eq!(
        quote_exec_arg(r"/opt/a\b/sheprd"),
        r#""/opt/a\\\\b/sheprd""#
    );
    assert_eq!(
        quote_exec_arg("/opt/a`id`/sheprd"),
        r#""/opt/a\\`id\\`/sheprd""#
    );
    assert_eq!(
        quote_exec_arg("/opt/it's;ok&here/sheprd"),
        r#""/opt/it's;ok&here/sheprd""#
    );
    assert_eq!(quote_exec_arg("/opt/100%/sheprd"), "/opt/100%%/sheprd");
    assert_eq!(
        quote_exec_arg("/opt/My 100%/sheprd"),
        r#""/opt/My 100%%/sheprd""#
    );
}

#[test]
fn desktop_entry_rejects_empty_control_or_non_utf8_executable_paths() {
    assert!(matches!(
        desktop_entry(Path::new("")),
        Err(Error::InvalidExecutablePath { .. })
    ));
    assert!(matches!(
        desktop_entry(Path::new("/opt/sheprd\nHidden=true")),
        Err(Error::InvalidExecutablePath { .. })
    ));
    assert!(matches!(
        desktop_entry(Path::new("/opt/sheprd\r\n")),
        Err(Error::InvalidExecutablePath { .. })
    ));
    let invalid_utf8 = Path::new(std::ffi::OsStr::from_bytes(b"/opt/\xff/sheprd"));
    assert!(matches!(
        desktop_entry(invalid_utf8),
        Err(Error::InvalidExecutablePath { .. })
    ));
}

#[test]
fn parse_state_respects_hidden_gnome_flag_sections_comments_and_bom() {
    assert_eq!(
        parse_state("[Desktop Entry]\nType=Application\nExec=/usr/bin/sheprd\n"),
        State::On
    );
    assert_eq!(
        parse_state("[Desktop Entry]\nHidden=false\nX-GNOME-Autostart-enabled=true\n"),
        State::On
    );
    assert_eq!(parse_state("[Desktop Entry]\nHidden=true\n"), State::Off);
    assert_eq!(
        parse_state("[Desktop Entry]\nHidden = True\nX-GNOME-Autostart-enabled=true\n"),
        State::Off
    );
    assert_eq!(
        parse_state("[Desktop Entry]\nX-GNOME-Autostart-enabled=false\n"),
        State::Off
    );
    assert_eq!(
        parse_state("[Desktop Entry]\nHidden=false\nX-GNOME-Autostart-enabled = False\n"),
        State::Off
    );
    // Keys outside [Desktop Entry] or commented out do not disable the entry.
    assert_eq!(
        parse_state(
            "[Desktop Entry]\n\
             # Hidden=true\n\
             # X-GNOME-Autostart-enabled=false\n\
             Type=Application\n\
             [Desktop Action other]\n\
             Hidden=true\n\
             X-GNOME-Autostart-enabled=false\n"
        ),
        State::On
    );
    // UTF-8 BOM and CRLF are handled cleanly.
    assert_eq!(
        parse_state("\u{feff}[Desktop Entry]\r\nType=Application\r\nHidden=true\r\n"),
        State::Off
    );
    assert_eq!(
        parse_state("\u{feff}[Desktop Entry]\r\nType=Application\r\n"),
        State::On
    );
    // Empty or malformed files without [Desktop Entry] are off.
    assert_eq!(parse_state(""), State::Off);
    assert_eq!(parse_state("Type=Application\n"), State::Off);
}

#[test]
fn disabled_on_disk_entry_reads_off_and_re_enabling_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let autostart = dir.path().join(AUTOSTART_DIR);
    let entry = autostart.join(DESKTOP_ENTRY);
    fs::create_dir_all(&autostart).unwrap();

    fs::write(&entry, "[Desktop Entry]\nType=Application\nHidden=true\n").unwrap();
    assert_eq!(state_in(dir.path()).unwrap(), State::Off);

    fs::write(
        &entry,
        "[Desktop Entry]\nType=Application\nX-GNOME-Autostart-enabled=false\n",
    )
    .unwrap();
    assert_eq!(state_in(dir.path()).unwrap(), State::Off);

    set_in(dir.path(), Some(Path::new("/usr/bin/sheprd"))).unwrap();
    assert_eq!(state_in(dir.path()).unwrap(), State::On);
}

#[test]
fn refuses_symlink_at_desktop_entry_without_touching_target() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside.txt");
    fs::write(&outside, "keep me").unwrap();

    let xdg = dir.path().join("xdg");
    let autostart = xdg.join(AUTOSTART_DIR);
    fs::create_dir_all(&autostart).unwrap();
    let entry = autostart.join(DESKTOP_ENTRY);
    symlink(&outside, &entry).unwrap();

    assert!(matches!(state_in(&xdg), Err(Error::UnsafePath { .. })));
    assert!(matches!(
        set_in(&xdg, Some(Path::new("/usr/bin/sheprd"))),
        Err(Error::UnsafePath { .. })
    ));
    assert!(matches!(set_in(&xdg, None), Err(Error::UnsafePath { .. })));
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep me");
    assert!(
        fs::symlink_metadata(&entry)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn refuses_symlink_at_autostart_directory_without_touching_target() {
    let dir = tempfile::tempdir().unwrap();
    let outside_dir = dir.path().join("outside-dir");
    fs::create_dir_all(&outside_dir).unwrap();
    let outside_entry = outside_dir.join(DESKTOP_ENTRY);
    fs::write(&outside_entry, "[Desktop Entry]\nType=Application\n").unwrap();

    let xdg = dir.path().join("xdg");
    fs::create_dir_all(&xdg).unwrap();
    symlink(&outside_dir, xdg.join(AUTOSTART_DIR)).unwrap();

    assert!(matches!(state_in(&xdg), Err(Error::UnsafePath { .. })));
    assert!(matches!(
        set_in(&xdg, Some(Path::new("/usr/bin/sheprd"))),
        Err(Error::UnsafePath { .. })
    ));
    assert!(matches!(set_in(&xdg, None), Err(Error::UnsafePath { .. })));
    assert!(outside_entry.is_file());
}

#[test]
fn refuses_directory_at_desktop_entry_path() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join(AUTOSTART_DIR).join(DESKTOP_ENTRY);
    fs::create_dir_all(&entry).unwrap();

    assert!(matches!(
        state_in(dir.path()),
        Err(Error::UnsafePath { .. })
    ));
    assert!(matches!(
        set_in(dir.path(), Some(Path::new("/usr/bin/sheprd"))),
        Err(Error::UnsafePath { .. })
    ));
    assert!(matches!(
        set_in(dir.path(), None),
        Err(Error::UnsafePath { .. })
    ));
}

#[test]
fn oversized_or_non_utf8_desktop_entry_returns_typed_read_error_with_source() {
    let dir = tempfile::tempdir().unwrap();
    let autostart = dir.path().join(AUTOSTART_DIR);
    let entry = autostart.join(DESKTOP_ENTRY);
    fs::create_dir_all(&autostart).unwrap();

    fs::write(&entry, vec![b'a'; (MAX_ENTRY_BYTES as usize) + 1]).unwrap();
    let err = state_in(dir.path()).unwrap_err();
    assert!(matches!(
        err,
        Error::Autostart {
            operation: "read",
            ..
        }
    ));
    assert!(err.source().is_some());

    fs::write(&entry, [0xff, 0xfe, 0xfd]).unwrap();
    let err = state_in(dir.path()).unwrap_err();
    assert!(matches!(
        err,
        Error::Autostart {
            operation: "read",
            ..
        }
    ));
    assert!(err.source().is_some());
}

fn make_executable(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, b"").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn resolve_executable_prefers_valid_appimage_else_current_exe() {
    let dir = tempfile::tempdir().unwrap();
    let appimage = dir.path().join("Sheprd.AppImage");
    make_executable(&appimage);

    let resolved = resolve_executable_with(
        Some(appimage.as_os_str().to_os_string()),
        None,
        None,
        None,
        || Ok(PathBuf::from("/tmp/.mount_abc/usr/bin/sheprd")),
    )
    .unwrap();
    assert_eq!(resolved, appimage);

    let non_exec_appimage = dir.path().join("NonExec.AppImage");
    fs::write(&non_exec_appimage, b"fake").unwrap();
    fs::set_permissions(&non_exec_appimage, fs::Permissions::from_mode(0o644)).unwrap();

    // Non-executable, relative, missing, or unset APPIMAGE falls back to current_exe.
    for value in [
        None,
        Some(OsString::new()),
        Some(non_exec_appimage.into_os_string()),
        Some(OsString::from("relative/Sheprd.AppImage")),
        Some(dir.path().join("missing.AppImage").into_os_string()),
    ] {
        let resolved = resolve_executable_with(value, None, None, None, || {
            Ok(PathBuf::from("/usr/bin/sheprd"))
        })
        .unwrap();
        assert_eq!(resolved, PathBuf::from("/usr/bin/sheprd"));
    }

    let err = resolve_executable_with(None, None, None, None, || Err(io::Error::other("boom")))
        .unwrap_err();
    assert!(matches!(err, Error::CurrentExe(_)));
    assert!(err.source().is_some());
}

#[test]
fn resolve_executable_never_pins_nix_store_path() {
    let dir = tempfile::tempdir().unwrap();
    let nix_exe = || Ok(PathBuf::from("/nix/store/abc123-sheprd-0.1.0/bin/sheprd"));

    // Earlier non-executable or relative PATH entries are skipped in favor of
    // a later absolute executable outside `/nix/store`.
    let non_exec_bin = dir.path().join("non-exec-bin");
    fs::create_dir_all(&non_exec_bin).unwrap();
    let non_exec_sheprd = non_exec_bin.join(COMMAND_NAME);
    fs::write(&non_exec_sheprd, b"").unwrap();
    fs::set_permissions(&non_exec_sheprd, fs::Permissions::from_mode(0o644)).unwrap();

    let path_bin = dir.path().join("path-bin");
    let path_sheprd = path_bin.join(COMMAND_NAME);
    make_executable(&path_sheprd);
    let joined_path = std::env::join_paths([
        Path::new("relative-bin"),
        non_exec_bin.as_path(),
        path_bin.as_path(),
    ])
    .unwrap();
    let resolved = resolve_executable_with(
        None,
        Some(OsString::from("/nix/store/abc123-sheprd-0.1.0/bin/sheprd")),
        Some(joined_path),
        None,
        nix_exe,
    )
    .unwrap();
    assert_eq!(resolved, path_sheprd);

    // When not on PATH, prefer a stable executable non-store argv[0] path.
    let custom_bin = dir.path().join("profile/bin/sheprd");
    make_executable(&custom_bin);
    let resolved = resolve_executable_with(
        None,
        Some(custom_bin.as_os_str().to_os_string()),
        Some(OsString::from("/nix/store/abc123-sheprd-0.1.0/bin")),
        None,
        nix_exe,
    )
    .unwrap();
    assert_eq!(resolved, custom_bin);

    // When neither PATH nor argv[0] yields a stable executable, check ~/.nix-profile/bin/sheprd.
    let home = dir.path().join("home");
    let nix_profile_bin = home.join(".nix-profile/bin").join(COMMAND_NAME);
    make_executable(&nix_profile_bin);
    let resolved = resolve_executable_with(
        None,
        Some(OsString::from("/nix/store/abc123-sheprd-0.1.0/bin/sheprd")),
        None,
        Some(home.as_os_str().to_os_string()),
        nix_exe,
    )
    .unwrap();
    assert_eq!(resolved, nix_profile_bin);

    // Otherwise fall back to bare `sheprd` rather than pinning `/nix/store`.
    let resolved = resolve_executable_with(
        None,
        Some(OsString::from("/nix/store/abc123-sheprd-0.1.0/bin/sheprd")),
        None,
        None,
        nix_exe,
    )
    .unwrap();
    assert_eq!(resolved, PathBuf::from(COMMAND_NAME));
}

#[test]
fn autostart_config_root_reads_process_xdg_or_falls_back_to_home() {
    let env = |pairs: &[(&str, &str)]| {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        }
    };

    assert_eq!(
        autostart_config_root_with(env(&[
            ("XDG_CONFIG_HOME", "/custom/xdg"),
            ("HOME", "/home/me")
        ]))
        .unwrap(),
        PathBuf::from("/custom/xdg")
    );
    assert_eq!(
        autostart_config_root_with(env(&[("HOME", "/home/me")])).unwrap(),
        PathBuf::from("/home/me/.config")
    );
    assert_eq!(
        autostart_config_root_with(env(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/me")])).unwrap(),
        PathBuf::from("/home/me/.config")
    );
    assert_eq!(
        autostart_config_root_with(env(&[
            ("XDG_CONFIG_HOME", "relative/xdg"),
            ("HOME", "/home/me")
        ])),
        Err(PathError::RelativeConfigRoot)
    );
    assert_eq!(
        autostart_config_root_with(env(&[])),
        Err(PathError::MissingHome)
    );
    assert_eq!(
        autostart_config_root_with(env(&[("HOME", "")])),
        Err(PathError::MissingHome)
    );
}
