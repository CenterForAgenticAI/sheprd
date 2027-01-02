//! Private directories for broker and VM tests that keep keys, settings, or sockets.

/// A temporary directory only its owner can write, whatever the umask: under
/// 002 a plain one is group-writable, which the broker rightly refuses.
#[allow(clippy::unwrap_used)]
pub(crate) fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}
