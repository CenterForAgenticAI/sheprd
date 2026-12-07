use super::*;
use std::path::Path;

#[test]
fn item_uri_encodes_absolute_paths_and_rejects_relative_paths() {
    #[cfg(unix)]
    {
        assert_eq!(
            item_uri(Path::new("/home/user/config-gpui.local.toml")).as_deref(),
            Some("file:///home/user/config-gpui.local.toml")
        );
        assert_eq!(
            item_uri(Path::new("/tmp/my notes/file #1?%20.txt")).as_deref(),
            Some("file:///tmp/my%20notes/file%20%231%3F%2520.txt")
        );
    }
    assert_eq!(item_uri(Path::new("relative/file.toml")), None);
}

#[test]
fn fallback_target_returns_directory_itself_and_parent_for_files() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "")?;

    assert_eq!(fallback_target(dir.path()), dir.path());
    assert_eq!(fallback_target(&file), dir.path());
    Ok(())
}
