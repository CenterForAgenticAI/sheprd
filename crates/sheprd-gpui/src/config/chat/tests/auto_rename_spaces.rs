use super::*;

#[test]
fn auto_rename_spaces_defaults_off_and_persists() {
    use crate::config::{Config, preferences::Preference};
    assert!(!Config::parse("").unwrap().chat.auto_rename_spaces);
    assert!(
        !Config::parse(crate::config::DEFAULT_CONFIG)
            .unwrap()
            .chat
            .auto_rename_spaces
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.local.toml");
    std::fs::write(&path, "[chat]\nlayout = \"cards\"\n").unwrap();
    for enabled in [true, false] {
        Config::save_preference_path(Preference::ChatAutoRenameSpaces(enabled), &path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        let parsed = Config::parse(&saved).unwrap();
        assert_eq!(parsed.chat.auto_rename_spaces, enabled);
        assert_eq!(parsed.chat.layout, ChatLayoutMode::Cards);
    }
    let daemon = dir.path().join("daemon.toml");
    Config::edit_key_at(&path, &daemon, "chat.auto_rename_spaces", Some(true.into())).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(Config::parse(&saved).unwrap().chat.auto_rename_spaces);
}
