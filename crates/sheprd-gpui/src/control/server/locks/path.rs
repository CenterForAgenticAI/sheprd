//! Canonical path normalization and component-aware prefix conflict matching
//! for path-scoped file locks. Canonicalization performs disk I/O and must run
//! on a background worker thread, never on the GPUI UI thread.

use std::{
    io,
    path::{Component, Path, PathBuf},
};

/// A canonicalized, lexically normalized absolute path paired with its
/// comparison components (case-folded on macOS and Windows).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct NormalizedPath {
    display: String,
    components: Vec<String>,
}

impl NormalizedPath {
    /// Human-readable canonical path string.
    pub(crate) fn as_str(&self) -> &str {
        &self.display
    }

    /// Builds a `NormalizedPath` from an already-resolved absolute path without
    /// touching the filesystem.
    pub(crate) fn from_resolved(path: &Path) -> Self {
        let mut display_buf = PathBuf::new();
        let mut components = Vec::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => {
                    display_buf.push(prefix.as_os_str());
                    components.push(normalize_component(&prefix.as_os_str().to_string_lossy()));
                }
                Component::RootDir => {
                    display_buf.push(component.as_os_str());
                    components.push("/".to_owned());
                }
                Component::CurDir => {}
                Component::ParentDir => {
                    if display_buf.pop() && components.len() > 1 {
                        components.pop();
                    }
                }
                Component::Normal(part) => {
                    display_buf.push(part);
                    components.push(normalize_component(&part.to_string_lossy()));
                }
            }
        }
        let display = display_buf.to_string_lossy().into_owned();
        Self {
            display,
            components,
        }
    }

    /// Component-aware prefix check: `self` is equal to or an ancestor of `other`.
    /// `src/foo` is NOT a prefix of `src/foobar`.
    pub(crate) fn is_prefix_of(&self, other: &Self) -> bool {
        self.components.len() <= other.components.len()
            && self
                .components
                .iter()
                .zip(&other.components)
                .all(|(a, b)| a == b)
    }

    /// Two paths conflict iff one is equal to or a component-prefix of the other.
    pub(crate) fn conflicts_with(&self, other: &Self) -> bool {
        self.is_prefix_of(other) || other.is_prefix_of(self)
    }
}

fn normalize_component(raw: &str) -> String {
    #[cfg(any(target_os = "macos", windows))]
    {
        raw.to_lowercase()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        raw.to_owned()
    }
}

/// Canonicalizes `raw` for locking on a background thread:
/// - Resolves symlinks for the longest existing prefix (including across `..`
///   segments after a symlink).
/// - Lexically normalizes remaining non-existent segments so not-yet-created
///   files (`Write`) still canonicalize under their real parent directory.
pub(crate) fn canonicalize_for_lock(raw: &Path) -> io::Result<NormalizedPath> {
    if !raw.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Lock path must be absolute: {}", raw.display()),
        ));
    }

    let mut resolved = PathBuf::new();
    let mut existing = true;

    for component in raw.components() {
        match component {
            Component::Prefix(prefix) => {
                resolved.push(prefix.as_os_str());
            }
            Component::RootDir => {
                resolved.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if existing && let Ok(canon) = std::fs::canonicalize(&resolved) {
                    resolved = canon;
                }
                resolved.pop();
                if let Ok(canon) = std::fs::canonicalize(&resolved) {
                    resolved = canon;
                    existing = true;
                }
            }
            Component::Normal(part) => {
                resolved.push(part);
                if existing {
                    match std::fs::canonicalize(&resolved) {
                        Ok(canon) => resolved = canon,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {
                            existing = false;
                        }
                        Err(_) => {
                            existing = false;
                        }
                    }
                }
            }
        }
    }

    Ok(NormalizedPath::from_resolved(&resolved))
}

/// Deduplicates and collapses redundant child paths within a single claim
/// request (e.g. claiming both `src/` and `src/a.rs` reduces to `src/`).
pub(crate) fn collapse_paths(paths: Vec<NormalizedPath>) -> Vec<NormalizedPath> {
    let mut result: Vec<NormalizedPath> = Vec::with_capacity(paths.len());
    for candidate in paths {
        if result
            .iter()
            .any(|existing| existing.is_prefix_of(&candidate))
        {
            continue;
        }
        result.retain(|existing| !candidate.is_prefix_of(existing));
        result.push(candidate);
    }
    result
}
