//! Persisting the `[greptile]` table (`api_url`, `tenant`, `security_findings`)
//! to `config-gpui.local.toml`. Credentials stay in `sheprd-credentials`.

#[cfg(feature = "greptile")]
use super::{Config, LOCAL_CONFIG, write_config};
#[cfg(feature = "greptile")]
use crate::Result;
#[cfg(feature = "greptile")]
use std::{fs, io::ErrorKind, path::Path};

#[cfg(feature = "greptile")]
impl Config {
    /// Saves the `[greptile]` table settings to the local override file.
    pub(crate) fn save_greptile(
        api_url: Option<&str>,
        tenant: Option<&str>,
        security_findings: bool,
    ) -> Result<()> {
        if let Some(url) = api_url.map(str::trim).filter(|s| !s.is_empty()) {
            sheprd_greptile::validate_api_url(url)?;
        }
        let (_lock, local) = Self::prepare_files(&Self::path()?)?;
        Self::save_greptile_path(&local, api_url, tenant, security_findings)
    }

    pub(crate) fn save_greptile_path(
        path: &Path,
        api_url: Option<&str>,
        tenant: Option<&str>,
        security_findings: bool,
    ) -> Result<()> {
        let result = (|| -> Result<()> {
            let text = match fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) if error.kind() == ErrorKind::NotFound => LOCAL_CONFIG.into(),
                Err(error) => return Err(error.into()),
            };
            let mut document = text.parse::<toml_edit::DocumentMut>()?;
            let table = document
                .entry("greptile")
                .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                .as_table_like_mut()
                .ok_or(crate::herdr_settings::Error::Table("greptile"))?;
            set_optional_str(table, "api_url", api_url);
            set_optional_str(table, "tenant", tenant);
            if security_findings {
                table.remove("security_findings");
            } else {
                table.insert("security_findings", toml_edit::value(false));
            }
            if table.is_empty() {
                document.remove("greptile");
            }
            write_config(path, &document.to_string())
        })();
        result.map_err(|error: crate::Error| error.at_path(path))
    }
}

#[cfg(feature = "greptile")]
fn set_optional_str(
    table: &mut dyn toml_edit::TableLike,
    key: &'static str,
    value: Option<&str>,
) {
    let trimmed = value.map(str::trim).filter(|s| !s.is_empty());
    match trimmed {
        Some(val) => {
            let mut item = toml_edit::Value::from(val);
            if let Some(previous) = table.get(key).and_then(toml_edit::Item::as_value) {
                *item.decor_mut() = previous.decor().clone();
            }
            table.insert(key, toml_edit::Item::Value(item));
        }
        None => {
            table.remove(key);
        }
    }
}
