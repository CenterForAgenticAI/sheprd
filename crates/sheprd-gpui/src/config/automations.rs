//! `[automations]` user settings: optional cross-host personal script sync and
//! pinned droplets shown in the sidebar shelf.

use super::{Config, LOCAL_CONFIG, files::write_config};
use crate::Result;
use serde::Deserialize;
use std::{fs, io::ErrorKind, path::Path};

const TABLE: &str = "automations";
const PINNED_KEY: &str = "pinned";
const MAX_PINNED: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AutomationsConfig {
    /// Push local personal scripts to connected SSH hosts on poll.
    pub sync_personal: bool,
    /// Automation script names or paths pinned to the sidebar Droplets shelf.
    pub pinned: Vec<String>,
}

impl AutomationsConfig {
    pub fn is_pinned(&self, name: &str, path: &str) -> bool {
        self.pinned
            .iter()
            .any(|entry| entry == name || entry == path)
    }
}

impl Config {
    /// Saves the updated pinned droplet list to `[automations] pinned` in
    /// `config-gpui.local.toml` under the managed-config lock.
    pub(crate) fn save_pinned_automations(pinned: &[String]) -> Result<Vec<String>> {
        let (_lock, local) = Self::prepare_files(&Self::path()?)?;
        Self::save_pinned_automations_path(pinned, &local)
    }

    pub(super) fn save_pinned_automations_path(
        pinned: &[String],
        path: &Path,
    ) -> Result<Vec<String>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => LOCAL_CONFIG.into(),
            Err(error) => return Err(error.into()),
        };
        let mut document = text.parse::<toml_edit::DocumentMut>()?;
        let mut deduped = Vec::new();
        for item in pinned {
            let trimmed = item.trim();
            if !trimmed.is_empty()
                && !deduped.iter().any(|existing| existing == trimmed)
                && deduped.len() < MAX_PINNED
            {
                deduped.push(trimmed.to_owned());
            }
        }
        if deduped.is_empty() {
            if let Some(table) = document
                .get_mut(TABLE)
                .and_then(toml_edit::Item::as_table_mut)
            {
                table.remove(PINNED_KEY);
                if table.is_empty() {
                    document.remove(TABLE);
                }
            }
        } else {
            let entry = document
                .entry(TABLE)
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
            if let Some(table) = entry.as_table_mut() {
                let array = toml_edit::Value::Array(deduped.iter().map(String::as_str).collect());
                table[PINNED_KEY] = toml_edit::Item::Value(array);
            }
        }
        write_config(path, &document.to_string())?;
        Ok(deduped)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Wrapper {
        #[serde(default)]
        automations: AutomationsConfig,
    }

    #[test]
    fn pinned_automations_round_trip_dedup_and_clear() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config-gpui.local.toml");

        let saved = Config::save_pinned_automations_path(
            &[
                "review-spaces".into(),
                "  ".into(),
                "review-spaces".into(),
                "/tmp/triage.luau".into(),
            ],
            &path,
        )
        .expect("save pinned");
        assert_eq!(saved, ["review-spaces", "/tmp/triage.luau"]);

        let raw = fs::read_to_string(&path).expect("read config");
        let parsed: Wrapper = toml::from_str(&raw).expect("parse config");
        assert_eq!(parsed.automations.pinned, saved);
        assert!(parsed.automations.is_pinned("review-spaces", "/other"));
        assert!(parsed.automations.is_pinned("other", "/tmp/triage.luau"));
        assert!(!parsed.automations.is_pinned("other", "/else"));

        let cleared = Config::save_pinned_automations_path(&[], &path).expect("clear pinned");
        assert!(cleared.is_empty());
        let raw = fs::read_to_string(&path).expect("read cleared");
        let parsed: Wrapper = toml::from_str(&raw).expect("parse cleared");
        assert!(parsed.automations.pinned.is_empty());
    }
}
