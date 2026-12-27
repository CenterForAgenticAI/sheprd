use super::*;

#[test]
fn traces_switches_are_independent_and_editable_by_cli() -> anyhow::Result<()> {
    let dir = TempDirectory::new()?;
    let path = dir.0.join("config-gpui.toml");
    let local = path.with_extension("local.toml");
    let daemon = dir.0.join("config.toml");
    fs::write(&local, "")?;
    let defaults = Config::check_files_at(&path, &daemon)?.traces;
    assert!(defaults.enabled && defaults.replicate);
    for key in ["traces.replicate", "traces.enabled"] {
        assert!(Config::edit_key_at(
            &local,
            &daemon,
            key,
            Some(parse_value("false"))
        )?);
        let settings = Config::check_files_at(&path, &daemon)?.traces;
        assert_eq!(settings.enabled, key == "traces.replicate");
        assert!(!settings.replicate);
        assert!(Config::edit_key_at(&local, &daemon, key, Some(parse_value("maybe"))).is_err());
    }
    Ok(())
}
