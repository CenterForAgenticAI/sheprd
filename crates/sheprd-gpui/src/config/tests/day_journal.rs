use super::*;

#[test]
fn the_day_journal_is_off_until_turned_on() -> anyhow::Result<()> {
    let dir = TempDirectory::new()?;
    let path = dir.0.join("config-gpui.toml");
    let local = path.with_extension("local.toml");
    let daemon = dir.0.join("config.toml");
    fs::write(&local, "")?;
    assert!(!Config::check_files_at(&path, &daemon)?.day_journal.enabled);
    let key = "day_journal.enabled";
    let on = Some(parse_value("true"));
    assert!(Config::edit_key_at(&local, &daemon, key, on)?);
    assert!(Config::check_files_at(&path, &daemon)?.day_journal.enabled);
    assert!(Config::edit_key_at(&local, &daemon, key, Some(parse_value("maybe"))).is_err());
    Ok(())
}
