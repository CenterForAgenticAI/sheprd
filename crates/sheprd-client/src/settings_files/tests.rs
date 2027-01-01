use super::*;

#[test]
fn state_follows_which_files_exist_and_whether_they_match() {
    assert_eq!(State::of(None, None), State::Fresh);
    assert_eq!(State::of(Some("a"), None), State::Personal);
    assert_eq!(State::of(None, Some("a")), State::Overrides);
    assert_eq!(State::of(Some("a"), Some("a")), State::Moving);
    assert_eq!(State::of(Some("a"), Some("b")), State::Conflict);
}

#[test]
fn only_a_file_without_the_header_is_personal() {
    assert_eq!(personal("theme = \"dark\"\n"), Some("theme = \"dark\"\n"));
    assert_eq!(personal(&format!("{MANAGED_HEADER}\n# x\n")), None);
    assert_eq!(personal(&format!("{MANAGED_HEADER}\r\n# x\r\n")), None);
}

#[test]
fn a_missing_file_reads_as_none() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read(&dir.path().join("none.toml")).unwrap(), None);
}

#[test]
fn chat_pi_program_prefers_overrides_then_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.toml");
    fs::write(&path, "[chat]\npi_program = \"pig\"\n").unwrap();
    assert_eq!(chat_pi_program_at(&path).unwrap(), Some(PiProgram::Pig));

    fs::write(overrides_path(&path), "[chat]\npi_program = \"pi-bolt\"\n").unwrap();
    assert_eq!(chat_pi_program_at(&path).unwrap(), Some(PiProgram::PiBolt));
}

#[test]
fn chat_pi_program_is_none_when_unset_or_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.toml");
    assert_eq!(chat_pi_program_at(&path).unwrap(), None);
    fs::write(&path, "[chat]\npi_program = \"nope\"\n").unwrap();
    assert_eq!(chat_pi_program_at(&path).unwrap(), None);
}

#[test]
fn chat_pi_program_falls_back_to_a_legacy_personal_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheprd").join("config-gpui.toml");
    let legacy = dir.path().join("herdr").join("config-gpui.toml");
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    fs::write(&legacy, "[chat]\npi_program = \"pi-bolt\"\n").unwrap();
    assert_eq!(chat_pi_program_at(&path).unwrap(), Some(PiProgram::PiBolt));

    // Sheprd's own files existing ends the legacy fallback, overrides win.
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(overrides_path(&path), "[chat]\npi_program = \"pig\"\n").unwrap();
    assert_eq!(chat_pi_program_at(&path).unwrap(), Some(PiProgram::Pig));
}

#[test]
fn chat_pi_program_reports_a_parse_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.toml");
    fs::write(&path, "[chat\npi_program = \"pig\"").unwrap();
    let error = chat_pi_program_at(&path).unwrap_err();
    assert!(matches!(error, SettingsError::Parse { .. }));
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn chat_pi_program_reports_a_read_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.toml");
    // A directory where the settings file belongs fails to read as text.
    fs::create_dir(&path).unwrap();
    let error = chat_pi_program_at(&path).unwrap_err();
    assert!(matches!(error, SettingsError::Read { .. }));
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn create_refuses_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    create(&path, "first").unwrap();
    assert_eq!(
        create(&path, "second").unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "first");
}

#[cfg(unix)]
#[test]
fn create_keeps_a_link_to_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let target = dir.path().join("dotfiles/config.toml");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert_eq!(read(&path).unwrap(), None);
    assert!(create(&path, "seed").is_err());
    assert_eq!(fs::read_link(&path).unwrap(), target);
}

#[cfg(unix)]
#[test]
fn replace_writes_through_a_link_and_keeps_the_file_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("real.toml");
    fs::write(&target, "old").unwrap();
    let path = dir.path().join("config.toml");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    replace(&path, "new").unwrap();
    assert_eq!(fs::read_link(&path).unwrap(), target);
    assert_eq!(fs::read_to_string(&target).unwrap(), "new");
    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

fn replace_for_remote(path: &Path, expected: &str, text: &str) -> io::Result<bool> {
    write_for_remote(path, Some(expected), text, || Ok(()))
}

#[cfg(unix)]
#[test]
fn remote_edits_and_locks_do_not_follow_substituted_links() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let target = dir.path().join("another.toml");
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(open_lock(&path).is_err());
    assert!(!target.exists());
    fs::write(&target, "unchanged").unwrap();
    assert!(open_for_remote_read(&path).is_err());
    assert!(replace_for_remote(&path, "unchanged", "changed").is_err());
    assert!(path.is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "unchanged");
}

#[test]
fn remote_replace_rechecks_the_current_file_before_renaming() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "same prefix, more text").unwrap();
    assert!(!replace_for_remote(&path, "same prefix", "new").unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), "same prefix, more text");
    assert!(replace_for_remote(&path, "same prefix, more text", "new").unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), "new");
}
