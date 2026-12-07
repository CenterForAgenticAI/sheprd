#![allow(clippy::unwrap_used)]

use super::*;
use crate::config::preferences::Preference;

#[test]
fn auto_pull_defaults_false_and_parses_overrides() {
    assert!(!Config::default().auto_pull);

    let config = Config::parse("auto_pull = true\n").unwrap();
    assert!(config.auto_pull);

    let config = Config::parse("auto_pull = false\n").unwrap();
    assert!(!config.auto_pull);
}

#[test]
fn auto_pull_saves_via_preference_and_cli_key_edit() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("config-gpui.local.toml");
    let daemon = dir.path().join("config.toml");

    Config::save_preference_path(Preference::AutoPull(true), &local).unwrap();
    let saved = fs::read_to_string(&local).unwrap();
    let parsed = Config::parse(&saved).unwrap();
    assert!(parsed.auto_pull);

    // `sheprd config set auto_pull false` goes through `edit_key_at`.
    assert!(Config::edit_key_at(&local, &daemon, "auto_pull", Some(parse_value("false"))).unwrap());
    let updated = fs::read_to_string(&local).unwrap();
    assert!(!Config::parse(&updated).unwrap().auto_pull);
}
