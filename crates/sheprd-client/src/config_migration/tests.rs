use super::*;
use std::fs;

#[test]
fn create_config_dir_sets_private_permissions_and_preserves_existing_directory() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("nested/sheprd");
    create_config_dir(&dir).unwrap();
    assert!(dir.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }
    // Calling again on an existing directory succeeds without failing.
    create_config_dir(&dir).unwrap();

    // A regular file blocking the directory path returns an error.
    let blocked = root.path().join("blocked");
    fs::write(&blocked, "not a dir").unwrap();
    assert!(create_config_dir(&blocked).is_err());
}

#[test]
fn move_entry_moves_file_and_directory_without_overwriting_destination() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    fs::create_dir_all(old.join("gpui-mods/my-mod")).unwrap();
    fs::write(old.join("gpui-mods/my-mod/mod.toml"), "name = 'my-mod'\n").unwrap();
    fs::write(old.join("chat-system-prompt.md"), "Be brief.").unwrap();

    assert!(migrate_entry(&old, &new, "gpui-mods").unwrap());
    assert!(!old.join("gpui-mods").exists());
    assert_eq!(
        fs::read_to_string(new.join("gpui-mods/my-mod/mod.toml")).unwrap(),
        "name = 'my-mod'\n"
    );

    // Pre-existing destination is never overwritten.
    fs::write(new.join("chat-system-prompt.md"), "New prompt.").unwrap();
    assert!(!migrate_entry(&old, &new, "chat-system-prompt.md").unwrap());
    assert_eq!(
        fs::read_to_string(new.join("chat-system-prompt.md")).unwrap(),
        "New prompt."
    );
    assert_eq!(
        fs::read_to_string(old.join("chat-system-prompt.md")).unwrap(),
        "Be brief."
    );
}

#[cfg(unix)]
#[test]
fn move_entry_preserves_symlinks_including_dangling_links() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    fs::create_dir_all(&old).unwrap();

    let target = root.path().join("dotfiles/local.toml");
    std::os::unix::fs::symlink(&target, old.join("dangling.toml")).unwrap();
    assert!(migrate_entry(&old, &new, "dangling.toml").unwrap());
    assert!(fs::symlink_metadata(old.join("dangling.toml")).is_err());
    assert_eq!(fs::read_link(new.join("dangling.toml")).unwrap(), target);

    // A dangling symlink at destination is also never overwritten.
    fs::write(old.join("protected.toml"), "old").unwrap();
    std::os::unix::fs::symlink(&target, new.join("protected.toml")).unwrap();
    assert!(!migrate_entry(&old, &new, "protected.toml").unwrap());
    assert_eq!(fs::read_link(new.join("protected.toml")).unwrap(), target);
}

#[test]
fn migrate_support_files_moves_sheprd_entries_and_leaves_herdr_daemon_files() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    fs::create_dir_all(old.join("gpui-mods/a")).unwrap();
    fs::write(old.join("gpui-mods/a/mod.toml"), "name = 'a'\n").unwrap();
    fs::create_dir_all(old.join("chat-prompts")).unwrap();
    fs::write(old.join("chat-prompts/instructions.md"), "Concise.").unwrap();
    fs::write(old.join("github-credentials"), "ghp_secret").unwrap();
    fs::write(old.join("github-credentials-account-01"), "ghp_extra").unwrap();
    fs::write(old.join("coder-credentials"), "coder_secret").unwrap();
    fs::write(old.join("gitlab-credentials"), "glpat_secret").unwrap();
    fs::write(old.join("azure-devops-credentials"), "ado_secret").unwrap();
    // Temp file written by sheprd-credentials must not be migrated.
    fs::write(old.join(".github-credentials-123-0"), "temp").unwrap();
    // Upstream Herdr files must stay untouched in herdr/.
    fs::write(old.join("config.toml"), "theme = 'nord'\n").unwrap();
    fs::create_dir_all(old.join("themes")).unwrap();
    fs::write(old.join("themes/mine"), "background=000000\n").unwrap();
    fs::create_dir_all(old.join("sessions/work")).unwrap();

    migrate_support_files(&old, &new);

    assert!(new.join("gpui-mods/a/mod.toml").is_file());
    assert!(new.join("chat-prompts/instructions.md").is_file());
    assert_eq!(
        fs::read_to_string(new.join("github-credentials")).unwrap(),
        "ghp_secret"
    );
    assert_eq!(
        fs::read_to_string(new.join("github-credentials-account-01")).unwrap(),
        "ghp_extra"
    );
    assert_eq!(
        fs::read_to_string(new.join("coder-credentials")).unwrap(),
        "coder_secret"
    );
    assert_eq!(
        fs::read_to_string(new.join("gitlab-credentials")).unwrap(),
        "glpat_secret"
    );
    assert_eq!(
        fs::read_to_string(new.join("azure-devops-credentials")).unwrap(),
        "ado_secret"
    );

    assert!(!new.join(".github-credentials-123-0").exists());
    assert!(old.join(".github-credentials-123-0").is_file());
    assert!(old.join("config.toml").is_file());
    assert!(old.join("themes/mine").is_file());
    assert!(old.join("sessions/work").is_dir());
    assert!(!new.join("config.toml").exists());
    assert!(!new.join("themes").exists());
    assert!(!new.join("sessions").exists());
}

#[cfg(unix)]
#[test]
fn migrate_credential_file_skips_symlinks_and_preserves_0600_mode() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    fs::create_dir_all(&old).unwrap();

    let secret = old.join("github-credentials");
    fs::write(&secret, "token").unwrap();
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o600)).unwrap();

    let linked = root.path().join("elsewhere");
    fs::write(&linked, "linked").unwrap();
    std::os::unix::fs::symlink(&linked, old.join("coder-credentials")).unwrap();

    assert!(migrate_credential_file(&old, &new, "github-credentials").unwrap());
    assert!(!migrate_credential_file(&old, &new, "coder-credentials").unwrap());

    let migrated = new.join("github-credentials");
    assert_eq!(fs::read_to_string(&migrated).unwrap(), "token");
    assert_eq!(
        fs::metadata(&migrated).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!new.join("coder-credentials").exists());
}

#[test]
fn legacy_config_dir_for_matches_only_sheprd_directory() {
    assert_eq!(
        local_path::legacy_config_dir_for(Path::new("/home/me/.config/sheprd")),
        Some(PathBuf::from("/home/me/.config/herdr"))
    );
    assert_eq!(
        local_path::legacy_config_dir_for(Path::new("/home/me/.config/other")),
        None
    );
}
