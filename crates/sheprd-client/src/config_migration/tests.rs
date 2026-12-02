use super::*;
use std::fs;

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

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

#[cfg(unix)]
#[test]
fn move_entry_adjusts_relative_symlinks_into_legacy_directory() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    let dotfiles = root.path().join("dotfiles");
    fs::create_dir_all(old.join("settings")).unwrap();
    fs::create_dir_all(&dotfiles).unwrap();
    fs::write(old.join("settings/local.toml"), "theme = 'Nord'\n").unwrap();
    fs::write(dotfiles.join("shared.toml"), "theme = 'Dracula'\n").unwrap();

    // Link into a subdirectory of `herdr/` that is not moved.
    std::os::unix::fs::symlink("settings/local.toml", old.join("config-gpui.local.toml")).unwrap();
    assert!(migrate_entry(&old, &new, "config-gpui.local.toml").unwrap());
    assert!(fs::symlink_metadata(old.join("config-gpui.local.toml")).is_err());
    assert_eq!(
        fs::read_link(new.join("config-gpui.local.toml")).unwrap(),
        Path::new("../herdr/settings/local.toml")
    );
    assert_eq!(
        fs::read_to_string(new.join("config-gpui.local.toml")).unwrap(),
        "theme = 'Nord'\n"
    );

    // Relative link to sibling `../dotfiles/shared.toml` keeps its exact target.
    std::os::unix::fs::symlink("../dotfiles/shared.toml", old.join("sibling.toml")).unwrap();
    assert!(migrate_entry(&old, &new, "sibling.toml").unwrap());
    assert_eq!(
        fs::read_link(new.join("sibling.toml")).unwrap(),
        Path::new("../dotfiles/shared.toml")
    );
    assert_eq!(
        fs::read_to_string(new.join("sibling.toml")).unwrap(),
        "theme = 'Dracula'\n"
    );

    // Dangling relative link inside `herdr/` is adjusted too.
    std::os::unix::fs::symlink("settings/missing.toml", old.join("dangling-rel.toml")).unwrap();
    assert!(migrate_entry(&old, &new, "dangling-rel.toml").unwrap());
    assert_eq!(
        fs::read_link(new.join("dangling-rel.toml")).unwrap(),
        Path::new("../herdr/settings/missing.toml")
    );
}

#[test]
fn migrate_support_files_moves_sheprd_entries_and_leaves_herdr_daemon_files() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    fs::create_dir_all(old.join("gpui-mods/a")).unwrap();
    #[cfg(unix)]
    set_mode(&old, 0o700);
    fs::write(old.join("gpui-mods/a/mod.toml"), "name = 'a'\n").unwrap();
    fs::create_dir_all(old.join("chat-prompts")).unwrap();
    fs::write(old.join("chat-prompts/instructions.md"), "Concise.").unwrap();

    #[cfg(unix)]
    for (name, value) in [
        ("github-credentials", "ghp_secret"),
        ("github-credentials-account-01", "ghp_extra"),
        ("coder-credentials", "coder_secret"),
        ("gitlab-credentials", "glpat_secret"),
        ("azure-devops-credentials", "ado_secret"),
    ] {
        let file = old.join(name);
        fs::write(&file, value).unwrap();
        set_mode(&file, 0o600);
    }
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
    #[cfg(unix)]
    for (name, expected) in [
        ("github-credentials", "ghp_secret"),
        ("github-credentials-account-01", "ghp_extra"),
        ("coder-credentials", "coder_secret"),
        ("gitlab-credentials", "glpat_secret"),
        ("azure-devops-credentials", "ado_secret"),
    ] {
        assert_eq!(fs::read_to_string(new.join(name)).unwrap(), expected);
    }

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
fn migrate_credential_file_enforces_directory_mode_file_mode_links_and_symlinks() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("herdr");
    let new = root.path().join("sheprd");
    fs::create_dir_all(&old).unwrap();
    set_mode(&old, 0o700);

    // Valid private credential migrates and preserves 0o600.
    let secret = old.join("github-credentials");
    fs::write(&secret, "token").unwrap();
    set_mode(&secret, 0o600);
    assert!(migrate_credential_file(&old, &new, "github-credentials").unwrap());
    let migrated = new.join("github-credentials");
    assert_eq!(fs::read_to_string(&migrated).unwrap(), "token");
    assert_eq!(
        fs::metadata(&migrated).unwrap().permissions().mode() & 0o777,
        0o600
    );

    // Symlinked credential is refused.
    let linked = root.path().join("elsewhere");
    fs::write(&linked, "linked").unwrap();
    set_mode(&linked, 0o600);
    std::os::unix::fs::symlink(&linked, old.join("coder-credentials")).unwrap();
    assert_eq!(
        migrate_credential_file(&old, &new, "coder-credentials")
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert!(!new.join("coder-credentials").exists());

    // Loose-permission credential (0o644) is refused.
    let loose = old.join("boat-api-key");
    fs::write(&loose, "loose").unwrap();
    set_mode(&loose, 0o644);
    assert_eq!(
        migrate_credential_file(&old, &new, "boat-api-key")
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert!(!new.join("boat-api-key").exists());

    // Hard-linked credential (nlink == 2) is refused.
    let hard = old.join("boxd-api-key");
    fs::write(&hard, "hard").unwrap();
    set_mode(&hard, 0o600);
    fs::hard_link(&hard, root.path().join("hard-alias")).unwrap();
    assert_eq!(
        migrate_credential_file(&old, &new, "boxd-api-key")
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert!(!new.join("boxd-api-key").exists());

    // Group-writable legacy directory is refused even when the file is 0o600.
    let valid_in_writable = old.join("gitlab-credentials");
    fs::write(&valid_in_writable, "secret").unwrap();
    set_mode(&valid_in_writable, 0o600);
    set_mode(&old, 0o770);
    assert_eq!(
        migrate_credential_file(&old, &new, "gitlab-credentials")
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert!(!new.join("gitlab-credentials").exists());
}

#[test]
fn rename_noreplace_never_overwrites_an_existing_file() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("src");
    let dst = root.path().join("dst");
    fs::write(&src, "stale").unwrap();
    fs::write(&dst, "fresh").unwrap();

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        assert!(!rename_noreplace(&src, &dst).unwrap());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "fresh");
        assert_eq!(fs::read_to_string(&src).unwrap(), "stale");
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (&src, &dst);
    }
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
