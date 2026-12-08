//! What the daemon last did, kept in a small file for `status`: when it
//! started, whether it reaches herdr-core, and its last post or failure.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// The report as written; times are seconds since 1970.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    #[serde(skip)]
    path: PathBuf,
    pub started_at: Option<u64>,
    /// The size and time of the program that wrote it, so the app can tell
    /// an update replaced it.
    pub program: Option<(u64, u64)>,
    pub connected: bool,
    pub posted_at: Option<u64>,
    pub failed_at: Option<u64>,
    pub error: Option<String>,
}

impl Report {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    /// The report at `path`, if one was written.
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn started(&mut self, program: Option<(u64, u64)>) {
        self.started_at = Some(now());
        self.program = program;
        self.connected = false;
        self.save();
    }

    pub fn connected(&mut self) {
        self.connected = true;
        self.save();
    }

    pub fn disconnected(&mut self) {
        self.connected = false;
        self.save();
    }

    /// A post went through, so the last failure no longer stands.
    pub fn posted(&mut self) {
        self.posted_at = Some(now());
        self.error = None;
        self.save();
    }

    pub fn failed(&mut self, error: &str) {
        self.failed_at = Some(now());
        self.error = Some(error.chars().take(512).collect());
        self.save();
    }

    /// Best effort: a report that cannot be written only leaves `status`
    /// knowing less.
    fn save(&self) {
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let temporary = self.path.with_extension("json.tmp");
        if std::fs::write(&temporary, bytes).is_ok() {
            let _ = std::fs::rename(&temporary, &self.path);
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}
