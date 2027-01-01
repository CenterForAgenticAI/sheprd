//! One paired computer's desktop preferences. Never transmit TOML, accept
//! arbitrary dotted keys, or edit the managed file or Herdr's shared config.
mod catalog;
mod error;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

use super::{Device, Shared};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::HeaderMap,
    routing::get,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use catalog::{Field, Scalar};
pub(crate) use error::Error;
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sheprd_client::{
    local_path,
    settings_files::{
        self,
        notifications::{Delivery, legacy_delivery},
    },
};
use std::{
    io::{self, Read},
    path::Path,
    sync::LazyLock,
    time::{Duration, Instant},
};
use toml_edit::{DocumentMut, Item};

// Bound blocking workers even while another process holds the desktop lock.
static REQUESTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
const MAX_BYTES: u64 = 1024 * 1024;
const URL: &str = "/api/v2/host-settings";

pub(super) fn routes() -> Router<Shared> {
    Router::new().route(URL, get(read).post(save).layer(DefaultBodyLimit::max(1024)))
}

#[derive(Serialize)]
struct Snapshot {
    platform: &'static str,
    revision: String,
    fields: Vec<Field>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    revision: String,
    key: String,
    value: Scalar,
}

async fn read(
    State(state): State<Shared>,
    _device: Device,
    headers: HeaderMap,
) -> Result<Json<Snapshot>, super::ApiError> {
    request(state, &headers, None).await
}

async fn save(
    State(state): State<Shared>,
    _device: Device,
    headers: HeaderMap,
    Json(edit): Json<Edit>,
) -> Result<Json<Snapshot>, super::ApiError> {
    request(state, &headers, Some(edit)).await
}

async fn request(
    state: Shared,
    headers: &HeaderMap,
    edit: Option<Edit>,
) -> Result<Json<Snapshot>, super::ApiError> {
    if state.demo {
        return Err(Error::Demo.into());
    }
    let token = SecretString::from(super::bearer(headers).ok_or(super::ApiError::Unauthorized)?);
    let permit = REQUESTS.try_acquire().map_err(|_| Error::Busy)?;
    let snapshot = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let base = local_path::config_dir()?.join("config-gpui.toml");
        let shared = local_path::herdr_config_path(sheprd_client::local_var);
        access_authorized(&base, &shared, edit, || {
            session_guard(&state, token.expose_secret())
        })
    })
    .await
    .map_err(Error::Worker)??;
    Ok(Json(snapshot))
}

// The Device extractor ran before the body arrived. Recheck that same
// session after waiting for the lock and serialize the rename with revoke.
fn session_guard<'a>(
    state: &'a Shared,
    token: &str,
) -> Result<std::sync::MutexGuard<'a, crate::auth::Auth>, Error> {
    let mut auth = state.auth();
    auth.authenticate(token, super::now_ms())
        .ok_or(Error::Unauthorized)?;
    Ok(auth)
}

fn read_file(path: &Path) -> Result<Option<String>, Error> {
    let file = match settings_files::open_for_remote_read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::PermissionDenied
            ) =>
        {
            return Err(Error::Unsafe);
        }
        other => other?,
    };
    if file.metadata()?.len() > MAX_BYTES {
        return Err(Error::Size);
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(Error::Size);
    }
    Ok(Some(text))
}

fn access_authorized<G>(
    base: &Path,
    shared: &Path,
    edit: Option<Edit>,
    authorize: impl Fn() -> Result<G, Error>,
) -> Result<Snapshot, Error> {
    if let Some(dir) = base.parent() {
        sheprd_client::config_migration::create_config_dir(dir)?;
    }
    let _lock =
        crate::app::enroll::lock_settings_until(base, Instant::now() + Duration::from_secs(2))?;
    drop(authorize()?);
    let local = settings_files::overrides_path(base);
    let original = read_file(base)?;
    let overrides = read_file(&local)?;
    // A first write must not hide an older personal file from desktop migration.
    if original.is_none()
        && overrides.is_none()
        && let Some(dir) = base.parent().and_then(local_path::legacy_config_dir_for)
        && (dir.join("config-gpui.toml").try_exists()?
            || dir.join("config-gpui.local.toml").try_exists()?)
    {
        return Err(Error::Migration);
    }
    let personal = original.as_deref().and_then(settings_files::personal);
    let (target, text, create) = match (personal, overrides.as_deref()) {
        (Some(_), Some(_)) => return Err(Error::Migration),
        (Some(text), None) => (base, text, false),
        (None, Some(text)) => (local.as_path(), text, false),
        (None, None) => (local.as_path(), settings_files::OVERRIDES_SEED, true),
    };
    let mut doc = text.parse::<DocumentMut>()?;
    let current = snapshot(&doc, target, create, text, shared);
    let Some(edit) = edit else {
        let _guard = authorize()?;
        return Ok(current);
    };
    if edit.revision != current.revision {
        return Err(Error::Conflict);
    }
    let field = current
        .fields
        .iter()
        .find(|f| f.key == edit.key)
        .ok_or(Error::Invalid)?;
    if !field.accepts(&edit.value) {
        return Err(Error::Invalid);
    }
    // The retired rail preset included the edge rail. Keep that separate
    // preference when replacing the preset, including an explicit opt-out.
    if field.key == "status_icons" && catalog::implicit_rail(&doc) {
        doc.insert("edge_rail", toml_edit::value(true));
    }
    let mut key = field.storage_key(&doc);
    let mut table = doc.as_table_mut() as &mut dyn toml_edit::TableLike;
    if let Some((section, name)) = key.split_once('.') {
        key = name;
        if !table.contains_key(section) {
            table.insert(section, Item::Table(toml_edit::Table::new()));
        }
        table = table
            .get_mut(section)
            .and_then(Item::as_table_like_mut)
            .ok_or(Error::Invalid)?;
    }
    let mut value = edit.value.into_toml();
    if let Some(previous) = table.get(key) {
        if previous.is_table_like() || previous.is_array() {
            return Err(Error::Invalid);
        }
        *value.decor_mut() = previous.as_value().ok_or(Error::Invalid)?.decor().clone();
    }
    table.insert(key, Item::Value(value));
    let changed = doc.to_string();
    if changed.len() as u64 > MAX_BYTES {
        return Err(Error::Size);
    }
    let checked = changed.parse::<DocumentMut>()?;
    if !settings_files::write_for_remote(target, (!create).then_some(text), &changed, &authorize)? {
        return Err(Error::Conflict);
    }
    let saved = snapshot(&checked, target, false, &changed, shared);
    let _guard = authorize()?;
    Ok(saved)
}

fn snapshot(doc: &DocumentMut, target: &Path, create: bool, text: &str, shared: &Path) -> Snapshot {
    // Only the effective fallback participates in the revision. No shared
    // configuration or arbitrary values are sent to the phone.
    let notifications = doc.get("notifications");
    let fallback = if notifications.and_then(|n| n.get("delivery")).is_some() {
        Delivery::default()
    } else {
        let enabled = notifications
            .and_then(|n| n.get("enabled"))
            .and_then(Item::as_bool);
        let legacy = read_file(shared)
            .ok()
            .flatten()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .and_then(|table| legacy_delivery(&table));
        Delivery::resolve(None, enabled, legacy)
    };
    // Bind a revision to one host process and file, including whether a first
    // write would create it. Don't expose a stable digest of private settings.
    static INSTANCE: LazyLock<uuid::Uuid> = LazyLock::new(uuid::Uuid::new_v4);
    let revision = Sha256::new()
        .chain_update(INSTANCE.as_bytes())
        .chain_update(target.as_os_str().as_encoded_bytes())
        .chain_update([0, u8::from(create)])
        .chain_update(fallback.name().as_bytes())
        .chain_update(text.as_bytes())
        .finalize();
    Snapshot {
        platform: match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            "linux" => "Linux",
            other => other,
        },
        revision: URL_SAFE_NO_PAD.encode(revision),
        fields: catalog::fields(doc, fallback),
    }
}
