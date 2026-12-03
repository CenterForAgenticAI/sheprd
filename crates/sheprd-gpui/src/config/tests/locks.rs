use super::*;

#[test]
fn locks_config_defaults_and_edits_cleanly() -> anyhow::Result<()> {
    let dir = TempDirectory::new()?;
    let config_path = dir.0.join("config-gpui.toml");
    let local_path = dir.0.join("config-gpui.local.toml");
    let daemon = dir.0.join("daemon.toml");
    fs::write(&local_path, "")?;

    let (value, layer) = Config::effective_value_at(&config_path, "locks.auto_hooks")?
        .context("locks.auto_hooks missing from defaults")?;
    assert_eq!(value.as_bool(), Some(false));
    assert_eq!(layer, Layer::Default);

    let changed = Config::edit_key_at(
        &local_path,
        &daemon,
        "locks.auto_hooks",
        Some(parse_value("true")),
    )?;
    assert!(changed);

    let (value, layer) = Config::effective_value_at(&config_path, "locks.auto_hooks")?
        .context("locks.auto_hooks missing after set")?;
    assert_eq!(value.as_bool(), Some(true));
    assert_eq!(layer, Layer::Local);

    let parsed = Config::check_files_at(&config_path, &daemon)?;
    assert!(parsed.locks.auto_hooks);
    assert_eq!(parsed.locks.hook_wait_seconds, 60);
    Ok(())
}
