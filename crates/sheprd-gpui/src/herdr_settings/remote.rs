//! Herdr's `experimental.pane_history` on an SSH host. That host's daemon owns
//! its panes and reads its own `config.toml`, so the switch is a read-modify-
//! write of the remote file over one-shot scripts. Blocking: call only from a
//! background worker.

use super::{Error, Experimental, HostFile, set};
use serde::Deserialize;
use sheprd_client::ScriptHost;
use std::sync::atomic::AtomicBool;
use toml_edit::DocumentMut;

/// One host's config as last read. Saving fails with `RemoteConflict` unless
/// the file still holds exactly this text.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RemotePaneHistory {
    text: Option<String>,
    pub enabled: bool,
}

impl std::fmt::Debug for RemotePaneHistory {
    // The file may hold private settings unrelated to this switch.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemotePaneHistory") // i18n: data
            .field("exists", &self.text.is_some())
            .field("enabled", &self.enabled)
            .finish()
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Parsed {
    #[serde(deserialize_with = "crate::lenient::or_default")]
    experimental: Experimental,
}

impl RemotePaneHistory {
    #[cfg(test)]
    pub(crate) fn parse_text(text: Option<String>) -> Result<Self, Error> {
        Self::parse(text)
    }

    fn parse(text: Option<String>) -> Result<Self, Error> {
        let parsed: Parsed = toml::from_str(text.as_deref().unwrap_or(""))?;
        Ok(Self {
            text,
            enabled: parsed.experimental.pane_history,
        })
    }

    pub(crate) fn load(host: ScriptHost<'_>, cancelled: &AtomicBool) -> crate::Result<Self> {
        Self::read(host, "", cancelled).map_err(crate::Error::from)
    }

    /// Writes the edit, then reads the file back, so the result is what the
    /// daemon will see on its next config reload.
    pub(crate) fn save(
        &self,
        host: ScriptHost<'_>,
        enabled: bool,
        cancelled: &AtomicBool,
    ) -> crate::Result<Self> {
        self.save_with(host, "", enabled, cancelled)
            .map_err(crate::Error::from)
    }

    /// `prefix` runs before each script; tests use it to point the scripts
    /// at a private path.
    fn save_with(
        &self,
        host: ScriptHost<'_>,
        prefix: &str,
        enabled: bool,
        cancelled: &AtomicBool,
    ) -> Result<Self, Error> {
        let mut document = self.text.as_deref().unwrap_or("").parse::<DocumentMut>()?;
        set(
            &mut document,
            &["experimental", "pane_history"],
            enabled.into(),
        )?;
        HostFile::Herdr.write_with(
            host,
            prefix,
            self.text.as_deref(),
            &document.to_string(),
            cancelled,
        )?;
        Self::read(host, prefix, cancelled)
    }

    fn read(host: ScriptHost<'_>, prefix: &str, cancelled: &AtomicBool) -> Result<Self, Error> {
        let text = HostFile::Herdr.read_with(host, prefix, cancelled)?;
        Self::parse(text)
    }
}

// The scripts run under the local `/bin/sh`, which `run_script` drives only on
// Linux and macOS.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;
