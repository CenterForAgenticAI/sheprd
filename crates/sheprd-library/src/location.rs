//! Where the library lives, and which link targets name a local file.
use std::path::{Component, Path, PathBuf, Prefix};

const FILE: &str = "library.sqlite3";

/// The library file, or `None` without a state directory.
pub fn path() -> Option<PathBuf> {
    Some(
        sheprd_client::local_path::state_dir()?
            .join("library")
            .join(FILE),
    )
}

/// The file on this machine a Markdown link's `target` names: an absolute
/// path, a `file:` URL, or a path relative to `cwd`.
pub fn local_target(target: &str, cwd: &Path) -> Option<PathBuf> {
    if target.is_empty() || target.contains('\n') {
        return None;
    }
    if target.starts_with("file:") {
        let url = url::Url::parse(target).ok()?;
        // A host other than this machine names a network share.
        if url
            .host_str()
            .is_some_and(|host| !host.is_empty() && host != "localhost")
        {
            return None;
        }
        return url.to_file_path().ok().filter(|path| !network(path));
    }
    // Opening a share's path makes Windows sign in to that server with the
    // user's credentials, so a link never names one.
    if target.starts_with("\\\\") || target.starts_with("//") {
        return None;
    }
    // Any other scheme, such as https: or data:, is not a file here. A
    // Windows drive letter looks like a one-letter scheme, so it is kept.
    if let Some((scheme, _)) = target.split_once(':')
        && scheme.len() > 1
        && scheme
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "+-.".contains(ch))
    {
        return None;
    }
    let path = Path::new(target);
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        cwd.join(path)
    };
    (!network(&path)).then_some(path)
}

/// Whether `path` names a network share or a device rather than a file on
/// this machine's own disks.
fn network(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(
            prefix.kind(),
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) | Prefix::DeviceNS(..) | Prefix::Verbatim(..)
        )
    ) || path.as_os_str().to_string_lossy().starts_with("//")
}
