use super::*;

#[test]
fn only_folders_that_look_like_profiles_are_listed_newest_first() {
    let home = tempfile::tempdir().unwrap();
    let older = Profile::new(home.path().join("1-1"));
    older.create().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let newer = Profile::new(home.path().join("2-2"));
    newer.create().unwrap();
    // A folder without `projects` is not a profile, and is never touched.
    std::fs::create_dir_all(home.path().join("other")).unwrap();
    std::fs::write(home.path().join("note.txt"), "x").unwrap();
    assert_eq!(profiles(home.path()), [newer, older]);
}

#[test]
fn a_profile_no_app_answers_for_is_not_running_and_cannot_be_quit() {
    let home = tempfile::tempdir().unwrap();
    let profile = Profile::new(home.path().join("1-1"));
    profile.create().unwrap();
    assert!(!profile.running());
    assert!(matches!(profile.quit(), Err(Error::Quit(_))));
    assert_eq!(profile.journal_entries(), 0);
    std::fs::write(profile.journal(), "{}\n{}\n").unwrap();
    assert_eq!(profile.journal_entries(), 2);
}

#[test]
fn the_profile_selects_herdr_core_and_nothing_else() {
    let home = tempfile::tempdir().unwrap();
    let profile = Profile::new(home.path().join("1-1"));
    profile.create().unwrap();
    let config = std::fs::read_to_string(
        profile
            .root()
            .join("config")
            .join(sheprd_client::local_path::CONFIG_DIR_NAME)
            .join("config-gpui.toml"),
    )
    .unwrap();
    assert_eq!(config.trim(), "terminal_backend = \"herdr-core\"");
}

#[cfg(unix)]
#[test]
fn a_home_too_long_for_sockets_moves_to_a_private_tmp_folder() {
    use std::os::unix::fs::PermissionsExt;
    let short = PathBuf::from("/s");
    assert_eq!(profile::home_in(short.clone()).unwrap(), short);
    let moved = profile::home_in(PathBuf::from(format!("/{}", "x".repeat(80)))).unwrap();
    assert!(
        moved.to_string_lossy().starts_with("/tmp/sheprd-demo-"),
        "{}",
        moved.display()
    );
    let mode = std::fs::metadata(&moved).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}
