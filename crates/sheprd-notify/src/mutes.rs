//! The mutes the app saved, as the daemon reads them: a muted device, and
//! the app's own workspaces and tabs of herdr-core terminals muted on their
//! own. The app alone writes the file (`notification_mutes` in the app);
//! this reader takes only what silences a Herdr 2 agent on this computer.
//! A missing or damaged file mutes nothing, as it does in the app.

use serde::Deserialize;
use std::path::Path;

/// The file's name in the app's state directory.
pub const FILE: &str = "notification-mutes.json";
/// The largest file read; the app's own bound is well below it.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// What a kept mute silences.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A workspace and every tab in it.
    Workspace,
    Tab,
}

#[derive(Debug, Default, Deserialize)]
struct Saved {
    #[serde(default)]
    hosts: Vec<String>,
    #[serde(default)]
    kept: Vec<Kept>,
}

#[derive(Debug, Deserialize)]
struct Kept {
    /// The saved tabs' scope the workspace or tab is kept in.
    scope: String,
    kind: Kind,
    id: String,
}

/// The mutes that silence Herdr 2 agents.
#[derive(Debug, Default)]
pub struct Mutes {
    hosts: Vec<String>,
    kept: Vec<Kept>,
}

impl Mutes {
    /// The mutes saved at `path`.
    pub fn load(path: &Path) -> Self {
        let bytes = match std::fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_FILE_BYTES => {
                tracing::warn!(path = %path.display(), "Ignoring an oversized mutes file");
                return Self::default();
            }
            Ok(_) => std::fs::read(path),
            Err(error) => Err(error),
        };
        match bytes {
            Ok(bytes) => Self::parse(&bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "Cannot read the mutes");
                Self::default()
            }
        }
    }

    pub fn parse(bytes: &[u8]) -> Self {
        match serde_json::from_slice::<Saved>(bytes) {
            Ok(saved) => Self {
                hosts: saved.hosts,
                kept: saved.kept,
            },
            Err(error) => {
                tracing::warn!(%error, "Ignoring damaged mutes");
                Self::default()
            }
        }
    }

    /// Whether the device `endpoint` is muted.
    pub fn host(&self, endpoint: &str) -> bool {
        self.hosts.iter().any(|host| host == endpoint)
    }

    /// Whether the app's workspace or tab `id` in `scope` is muted on its own.
    pub fn kept(&self, scope: &str, kind: Kind, id: &str) -> bool {
        self.kept
            .iter()
            .any(|mute| mute.scope == scope && mute.kind == kind && mute.id == id)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_device_and_kept_mutes_and_nothing_from_a_damaged_file() {
        let mutes = Mutes::parse(
            br#"{"mutes":[{"endpoint":"local","session":"","scope":"tab","id":"1","boot":"b","label":"x"}],
                "hosts":["build-box"],
                "kept":[{"scope":"local:/s","kind":"tab","id":"7","muted_at":1},
                        {"scope":"local:/s","kind":"workspace","id":"w-2","muted_at":1}]}"#,
        );
        assert!(mutes.host("build-box"));
        assert!(!mutes.host("local"));
        assert!(mutes.kept("local:/s", Kind::Tab, "7"));
        assert!(!mutes.kept("local:/s", Kind::Workspace, "7"));
        assert!(mutes.kept("local:/s", Kind::Workspace, "w-2"));
        assert!(!mutes.kept("other", Kind::Tab, "7"));
        // A file from before devices or kept tabs could be muted.
        assert!(!Mutes::parse(br#"{"mutes":[]}"#).host("local"));
        assert!(!Mutes::parse(b"not json").host("build-box"));
    }

    #[test]
    fn a_missing_file_mutes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!Mutes::load(&dir.path().join(FILE)).host("local"));
    }
}
