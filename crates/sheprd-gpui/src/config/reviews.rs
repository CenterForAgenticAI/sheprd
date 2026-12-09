//! Persisting the `[reviews]` table (the review services list) to
//! `config-gpui.local.toml`. Saving also drops the legacy `[greptile]`
//! table, whose settings the list already carries. Credentials stay in
//! `sheprd-credentials`.

#[cfg(feature = "reviews")]
use super::{Config, LOCAL_CONFIG, write_config};
#[cfg(feature = "reviews")]
use crate::Result;
#[cfg(feature = "reviews")]
use sheprd_review::{ReviewsConfig, ServiceConfig};
#[cfg(feature = "reviews")]
use std::{fs, io::ErrorKind, path::Path};

#[cfg(feature = "reviews")]
impl Config {
    /// Saves the review services list to the local override file.
    pub(crate) fn save_reviews(reviews: &ReviewsConfig) -> Result<()> {
        reviews.check()?;
        let (_lock, local) = Self::prepare_files(&Self::path()?)?;
        Self::save_reviews_path(&local, reviews)
    }

    pub(crate) fn save_reviews_path(path: &Path, reviews: &ReviewsConfig) -> Result<()> {
        let result = (|| -> Result<()> {
            let text = match fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) if error.kind() == ErrorKind::NotFound => LOCAL_CONFIG.into(),
                Err(error) => return Err(error.into()),
            };
            let mut document = text.parse::<toml_edit::DocumentMut>()?;
            document.remove("greptile");
            document.remove("reviews");
            if *reviews != ReviewsConfig::default() {
                document.insert("reviews", toml_edit::Item::Table(reviews_table(reviews)));
            }
            write_config(path, &document.to_string())
        })();
        result.map_err(|error: crate::Error| error.at_path(path))
    }
}

#[cfg(feature = "reviews")]
fn reviews_table(reviews: &ReviewsConfig) -> toml_edit::Table {
    let mut table = toml_edit::Table::new();
    // Only `[[reviews.services]]` headers unless the table has its own keys.
    table.set_implicit(true);
    if reviews.allow_plaintext_credentials {
        table.insert("allow_plaintext_credentials", toml_edit::value(true));
    }
    if reviews.services.is_empty() {
        // Written out, or loading would bring back the default Greptile.
        table.insert("services", toml_edit::value(toml_edit::Array::new()));
    } else {
        let mut services = toml_edit::ArrayOfTables::new();
        for service in &reviews.services {
            services.push(service_table(service));
        }
        table.insert("services", toml_edit::Item::ArrayOfTables(services));
    }
    table
}

/// One `[[reviews.services]]` entry, writing only what differs from the
/// defaults besides `id` and `kind`.
#[cfg(feature = "reviews")]
fn service_table(service: &ServiceConfig) -> toml_edit::Table {
    let mut table = toml_edit::Table::new();
    table.insert("id", toml_edit::value(service.id.as_str()));
    table.insert("kind", toml_edit::value(service.kind.key()));
    let trimmed = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    if !service.name.trim().is_empty() {
        table.insert("name", toml_edit::value(service.name.trim()));
    }
    if !service.enabled {
        table.insert("enabled", toml_edit::value(false));
    }
    for (key, value) in [
        ("api_url", trimmed(&service.api_url)),
        ("tenant", trimmed(&service.tenant)),
        ("oauth_client_id", trimmed(&service.oauth_client_id)),
    ] {
        if let Some(value) = value {
            table.insert(key, toml_edit::value(value));
        }
    }
    if !service.security_findings {
        table.insert("security_findings", toml_edit::value(false));
    }
    table
}
