use super::*;

#[test]
fn migrates_local_overrides_and_support_files_from_herdr_to_sheprd() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(legacy_dir.join("gpui-mods/agents"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&legacy_dir, fs::Permissions::from_mode(0o700))?;
    }
    fs::write(
        legacy_dir.join("gpui-mods/agents/mod.toml"),
        "name = 'agents'\n",
    )?;
    fs::write(
        legacy_dir.join("config-gpui.toml"),
        format!("{MANAGED_HEADER}\ntheme = 'Default'\n"),
    )?;
    fs::write(
        legacy_dir.join("config-gpui.local.toml"),
        "layout = 'compact'\ntheme = 'Nord'\n",
    )?;
    fs::write(legacy_dir.join("config.toml"), "theme = 'dracula'\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let cred = legacy_dir.join("github-credentials");
        fs::write(&cred, "ghp_token")?;
        fs::set_permissions(&cred, fs::Permissions::from_mode(0o600))?;
    }

    let path = new_dir.join("config-gpui.toml");
    let local = new_dir.join("config-gpui.local.toml");
    let daemon = legacy_dir.join("config.toml");

    // Read-only startup and CLI queries see the unmigrated config without writing.
    let startup = Config::load_startup_path(&path, &daemon)?;
    assert_eq!(startup.theme, "Nord");
    assert_eq!(startup.layout.mode, LayoutMode::from(Density::Compact));
    assert!(!new_dir.exists());
    assert_eq!(
        Config::effective_value_at(&path, "theme")?,
        Some((toml::Value::String("Nord".into()), Layer::Local))
    );
    assert!(!new_dir.exists());

    // Full load migrates settings and support files into `sheprd/`.
    let loaded = Config::load_path(&path, &daemon)?;
    assert_eq!(loaded.theme, "Nord");
    assert_eq!(loaded.layout.mode, LayoutMode::from(Density::Compact));
    assert_eq!(
        fs::read_to_string(&local)?,
        "layout = 'compact'\ntheme = 'Nord'\n"
    );
    assert_eq!(fs::read_to_string(&path)?, DEFAULT_CONFIG);
    assert!(!legacy_dir.join("config-gpui.local.toml").exists());
    assert!(!legacy_dir.join("config-gpui.toml").exists());
    assert!(new_dir.join("gpui-mods/agents/mod.toml").is_file());
    assert!(!legacy_dir.join("gpui-mods").exists());
    #[cfg(unix)]
    {
        assert_eq!(
            fs::read_to_string(new_dir.join("github-credentials"))?,
            "ghp_token"
        );
        assert!(!legacy_dir.join("github-credentials").exists());
    }
    // Herdr's own daemon config stays untouched in `herdr/`.
    assert_eq!(
        fs::read_to_string(legacy_dir.join("config.toml"))?,
        "theme = 'dracula'\n"
    );
    Ok(())
}

#[test]
fn migrates_into_existing_sheprd_directory_with_moonframe_files() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(&legacy_dir)?;
    fs::create_dir_all(new_dir.join("mods/header"))?;
    fs::write(new_dir.join("main.luau"), "-- custom layout\n")?;
    fs::write(new_dir.join("mods/header/main.luau"), "-- custom header\n")?;
    fs::write(
        legacy_dir.join("config-gpui.local.toml"),
        "theme = 'Dracula'\n",
    )?;

    let path = new_dir.join("config-gpui.toml");
    let daemon = legacy_dir.join("config.toml");

    assert_eq!(Config::load_startup_path(&path, &daemon)?.theme, "Dracula");
    assert_eq!(Config::load_path(&path, &daemon)?.theme, "Dracula");
    assert_eq!(
        fs::read_to_string(new_dir.join("main.luau"))?,
        "-- custom layout\n"
    );
    assert_eq!(
        fs::read_to_string(new_dir.join("mods/header/main.luau"))?,
        "-- custom header\n"
    );
    assert_eq!(
        fs::read_to_string(new_dir.join("config-gpui.local.toml"))?,
        "theme = 'Dracula'\n"
    );
    Ok(())
}

#[test]
fn migrates_legacy_personal_config_gpui_toml_from_herdr() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(&legacy_dir)?;
    let personal = "# personal config\ntheme = 'Nord'\n[terminal]\nsize = 17\n";
    fs::write(legacy_dir.join("config-gpui.toml"), personal)?;

    let path = new_dir.join("config-gpui.toml");
    let daemon = legacy_dir.join("config.toml");

    assert_eq!(Config::load_startup_path(&path, &daemon)?.theme, "Nord");
    let loaded = Config::load_path(&path, &daemon)?;
    assert_eq!(loaded.theme, "Nord");
    assert_eq!(loaded.terminal.size, 17.);
    assert_eq!(
        fs::read_to_string(new_dir.join("config-gpui.local.toml"))?,
        personal
    );
    assert_eq!(fs::read_to_string(&path)?, DEFAULT_CONFIG);
    assert!(!legacy_dir.join("config-gpui.toml").exists());
    Ok(())
}

#[test]
fn legacy_conflict_and_invalid_personal_file_never_overwrite() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(&legacy_dir)?;
    let path = new_dir.join("config-gpui.toml");
    let daemon = legacy_dir.join("config.toml");

    // Invalid personal config stops migration and preserves the original file.
    fs::write(legacy_dir.join("config-gpui.toml"), "theme = [\n")?;
    assert!(Config::load_path(&path, &daemon).is_err());
    assert_eq!(
        fs::read_to_string(legacy_dir.join("config-gpui.toml"))?,
        "theme = [\n"
    );
    assert!(!new_dir.join("config-gpui.local.toml").exists());

    // Conflicting personal + local files in `herdr/` report MigrationConflict.
    fs::write(legacy_dir.join("config-gpui.toml"), "theme = 'Nord'\n")?;
    fs::write(
        legacy_dir.join("config-gpui.local.toml"),
        "theme = 'Dracula'\n",
    )?;
    assert!(matches!(
        Config::load_path(&path, &daemon),
        Err(crate::Error::Settings(Error::MigrationConflict { .. }))
    ));
    assert!(!new_dir.join("config-gpui.local.toml").exists());
    Ok(())
}

#[test]
fn existing_sheprd_config_is_never_overwritten_by_legacy_herdr_config() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(&legacy_dir)?;
    fs::create_dir_all(&new_dir)?;
    fs::write(
        legacy_dir.join("config-gpui.local.toml"),
        "theme = 'Nord'\n",
    )?;
    fs::write(
        new_dir.join("config-gpui.local.toml"),
        "theme = 'Dracula'\n",
    )?;

    let path = new_dir.join("config-gpui.toml");
    let daemon = legacy_dir.join("config.toml");

    assert_eq!(Config::load_path(&path, &daemon)?.theme, "Dracula");
    assert_eq!(
        fs::read_to_string(new_dir.join("config-gpui.local.toml"))?,
        "theme = 'Dracula'\n"
    );
    assert_eq!(
        fs::read_to_string(legacy_dir.join("config-gpui.local.toml"))?,
        "theme = 'Nord'\n"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlinked_legacy_overrides_preserve_their_symlink_on_migration() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    let dotfiles = temp.0.join("dotfiles");
    fs::create_dir_all(&legacy_dir)?;
    fs::create_dir_all(&dotfiles)?;
    let target = dotfiles.join("config-gpui.local.toml");
    fs::write(&target, "theme = 'Nord'\n")?;
    std::os::unix::fs::symlink(&target, legacy_dir.join("config-gpui.local.toml"))?;

    let path = new_dir.join("config-gpui.toml");
    let local = new_dir.join("config-gpui.local.toml");
    let daemon = legacy_dir.join("config.toml");

    assert_eq!(Config::load_path(&path, &daemon)?.theme, "Nord");
    assert_eq!(fs::read_link(&local)?, target);
    assert!(fs::symlink_metadata(legacy_dir.join("config-gpui.local.toml")).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn relative_symlink_into_herdr_subdirectory_still_loads_after_migration() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(legacy_dir.join("settings"))?;
    fs::write(legacy_dir.join("settings/local.toml"), "theme = 'Nord'\n")?;
    std::os::unix::fs::symlink(
        "settings/local.toml",
        legacy_dir.join("config-gpui.local.toml"),
    )?;

    let path = new_dir.join("config-gpui.toml");
    let local = new_dir.join("config-gpui.local.toml");
    let daemon = legacy_dir.join("config.toml");

    assert_eq!(Config::load_path(&path, &daemon)?.theme, "Nord");
    assert_eq!(
        fs::read_link(&local)?,
        Path::new("../herdr/settings/local.toml")
    );
    assert!(fs::symlink_metadata(legacy_dir.join("config-gpui.local.toml")).is_err());
    assert_eq!(Config::load_path(&path, &daemon)?.theme, "Nord");
    Ok(())
}

#[test]
fn simultaneous_herdr_to_sheprd_migration_keeps_user_settings() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let legacy_dir = temp.0.join("herdr");
    let new_dir = temp.0.join("sheprd");
    fs::create_dir_all(&legacy_dir)?;
    fs::write(
        legacy_dir.join("config-gpui.local.toml"),
        "theme = 'Nord'\n",
    )?;

    let path = new_dir.join("config-gpui.toml");
    let daemon = legacy_dir.join("config.toml");
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| Config::load_path(&path, &daemon)))
            .collect();
        for handle in handles {
            let config = handle
                .join()
                .map_err(|_| anyhow::anyhow!("config loader panicked"))??;
            assert_eq!(config.theme, "Nord");
        }
        anyhow::Ok(())
    })?;
    assert_eq!(
        fs::read_to_string(new_dir.join("config-gpui.local.toml"))?,
        "theme = 'Nord'\n"
    );
    Ok(())
}
