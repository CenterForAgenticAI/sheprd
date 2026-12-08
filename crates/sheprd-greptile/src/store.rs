//! Credential storage for Greptile sign-ins: OS keyring in release builds
//! (macOS Keychain, Linux Secret Service, Windows Credential Manager) or a
//! private `0600` file via `sheprd-credentials`, with `GREPTILE_API_KEY`
//! environment variable precedence.

use crate::{Error, Result};
use chrono::{DateTime, Utc};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sheprd_credentials::{Entry, Store, read_entry, save_entry};
use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// Environment variable checked ahead of saved credentials.
pub const ENV_API_KEY: &str = "GREPTILE_API_KEY";

/// Maximum length of a bare API key or access token.
const MAX_TOKEN_LEN: usize = 8 * 1024;

const ENTRY: Entry<Error> = Entry {
    service: "dev.herdr.gpui.greptile",
    account: "credentials",
    label: "Sheprd Greptile sign-in",
    file: c"greptile-credentials",
    validate: validate_record,
};

/// Where the active credential came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// `GREPTILE_API_KEY` environment variable (read-only from the app).
    Environment,
    /// Saved Greptile organization API key.
    ApiKey,
    /// Saved browser OAuth 2.0 session.
    OAuth,
}

/// Persisted credential payload (serialized as JSON inside `sheprd-credentials`).
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavedCredential {
    ApiKey {
        #[serde(serialize_with = "serialize_secret")]
        token: SecretString,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        organization: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    OAuth {
        #[serde(serialize_with = "serialize_secret")]
        access_token: SecretString,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            serialize_with = "serialize_opt_secret"
        )]
        refresh_token: Option<SecretString>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at: Option<DateTime<Utc>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token_endpoint: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tenant: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<String>,
    },
}

fn serialize_secret<S>(secret: &SecretString, serializer: S) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(secret.expose_secret())
}

fn serialize_opt_secret<S>(
    secret: &Option<SecretString>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    match secret {
        Some(secret) => serializer.serialize_some(secret.expose_secret()),
        None => serializer.serialize_none(),
    }
}

impl std::fmt::Debug for SavedCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ApiKey {
                organization,
                label,
                ..
            } => f
                .debug_struct("ApiKey")
                .field("organization", organization)
                .field("label", label)
                .field("token", &"[redacted]")
                .finish(),
            Self::OAuth {
                expires_at,
                tenant,
                email,
                ..
            } => f
                .debug_struct("OAuth")
                .field("expires_at", expires_at)
                .field("tenant", tenant)
                .field("email", email)
                .field("access_token", &"[redacted]")
                .finish(),
        }
    }
}

impl SavedCredential {
    /// Bearer token for `Authorization: Bearer ...`.
    pub fn bearer(&self) -> &SecretString {
        match self {
            Self::ApiKey { token, .. } => token,
            Self::OAuth { access_token, .. } => access_token,
        }
    }

    /// Source kind of this saved credential.
    pub fn source(&self) -> Source {
        match self {
            Self::ApiKey { .. } => Source::ApiKey,
            Self::OAuth { .. } => Source::OAuth,
        }
    }

    /// Optional tenant handle/ID (applies to OAuth credentials; API keys are
    /// already bound to a single organization).
    pub fn tenant(&self) -> Option<&str> {
        match self {
            Self::ApiKey { .. } => None,
            Self::OAuth { tenant, .. } => tenant.as_deref().filter(|s| !s.is_empty()),
        }
    }

    /// Human-readable account identity for Settings display.
    pub fn display_identity(&self) -> Option<&str> {
        match self {
            Self::ApiKey {
                label,
                organization,
                ..
            } => label
                .as_deref()
                .or(organization.as_deref())
                .filter(|s| !s.is_empty()),
            Self::OAuth { email, tenant, .. } => email
                .as_deref()
                .or(tenant.as_deref())
                .filter(|s| !s.is_empty()),
        }
    }

    /// Whether an OAuth access token is expired or within 60 seconds of expiry.
    pub fn needs_refresh(&self, now: DateTime<Utc>) -> bool {
        match self {
            Self::ApiKey { .. } => false,
            Self::OAuth { expires_at, .. } => {
                expires_at.is_some_and(|exp| exp <= now + chrono::Duration::seconds(60))
            }
        }
    }
}

/// Active credential resolved from the environment or persistent store.
#[derive(Clone)]
pub struct ResolvedCredential {
    pub source: Source,
    pub credential: SavedCredential,
}

impl std::fmt::Debug for ResolvedCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedCredential")
            .field("source", &self.source)
            .field("credential", &self.credential)
            .finish()
    }
}

/// Selects the credential store using `sheprd-credentials` policy.
pub fn select_store(allow_plaintext: bool) -> Store {
    Store::for_policy(allow_plaintext)
}

/// Validates a raw token string (non-empty, bounded, no control chars/whitespace).
pub fn validate_token(raw: &str) -> Result<SecretString> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_TOKEN_LEN
        || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return Err(Error::InvalidCredential);
    }
    Ok(SecretString::from(trimmed.to_owned()))
}

fn validate_record(secret: &SecretString) -> Result<()> {
    let raw = secret.expose_secret();
    if raw.len() > sheprd_credentials::LIMIT {
        return Err(Error::InvalidCredential);
    }
    let parsed: SavedCredential =
        serde_json::from_str(raw).map_err(|_| Error::InvalidCredential)?;
    validate_token(parsed.bearer().expose_secret())?;
    Ok(())
}

/// Serializes credential writes in this process, so a token renewal that
/// ends after a sign-out or another sign-in cannot write the old account back.
static WRITES: Mutex<()> = Mutex::new(());

fn write_lock() -> MutexGuard<'static, ()> {
    WRITES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Serializes and saves `credential` (or removes it when `None`) in `store`.
/// Blocks on the OS keyring or disk; call from a background worker.
pub fn save(store: Store, directory: &Path, credential: Option<&SavedCredential>) -> Result<()> {
    let _writing = write_lock();
    save_unlocked(store, directory, credential)
}

fn save_unlocked(
    store: Store,
    directory: &Path,
    credential: Option<&SavedCredential>,
) -> Result<()> {
    let encoded = match credential {
        Some(cred) => {
            validate_token(cred.bearer().expose_secret())?;
            let json = serde_json::to_string(cred)?;
            Some(SecretString::from(json))
        }
        None => None,
    };
    save_entry(store, &ENTRY, directory, encoded.as_ref())
}

/// Reads the persisted credential from `store`, ignoring environment variables.
pub fn read_saved(store: Store, directory: &Path) -> Result<Option<SavedCredential>> {
    let Some(secret) = read_entry(store, &ENTRY, directory)? else {
        return Ok(None);
    };
    let parsed: SavedCredential =
        serde_json::from_str(secret.expose_secret()).map_err(|_| Error::InvalidCredential)?;
    validate_token(parsed.bearer().expose_secret())?;
    Ok(Some(parsed))
}

/// Resolves the active Greptile credential: `GREPTILE_API_KEY` env var first,
/// then the saved credential in `store`.
pub fn resolve(store: Store, directory: &Path) -> Result<Option<ResolvedCredential>> {
    resolve_with_env(store, directory, std::env::var(ENV_API_KEY).ok().as_deref())
}

/// [`resolve`], then renews an expiring OAuth access token and saves the
/// renewed credential. A failed renewal keeps the old token, so the caller's
/// request reports the server's answer rather than a refresh error.
///
/// The renewal is saved only while the stored credential is still the one it
/// renewed, so a background request never undoes a sign-out or another
/// sign-in made meanwhile. Nor does it carry on with the new account: the
/// caller's settings may name the old one's server, so a replaced credential
/// is [`Error::CredentialChanged`] and a removed one is `None`.
pub fn resolve_fresh(
    store: Store,
    directory: &Path,
    custom_server: bool,
) -> Result<Option<ResolvedCredential>> {
    resolve_fresh_with_env(
        store,
        directory,
        custom_server,
        std::env::var(ENV_API_KEY).ok().as_deref(),
    )
}

pub(crate) fn resolve_fresh_with_env(
    store: Store,
    directory: &Path,
    custom_server: bool,
    env_key: Option<&str>,
) -> Result<Option<ResolvedCredential>> {
    let Some(mut resolved) = resolve_with_env(store, directory, env_key)? else {
        return Ok(None);
    };
    if !resolved.credential.needs_refresh(Utc::now()) {
        return Ok(Some(resolved));
    }
    let Ok(refreshed) = crate::oauth::refresh(&resolved.credential, custom_server) else {
        return Ok(Some(resolved));
    };
    let _writing = write_lock();
    let renewed = resolved.credential.bearer().expose_secret();
    match read_saved(store, directory)? {
        None => return Ok(None),
        Some(saved) if saved.bearer().expose_secret() != renewed => {
            return Err(Error::CredentialChanged);
        }
        Some(_) => {}
    }
    if let Err(error) = save_unlocked(store, directory, Some(&refreshed)) {
        tracing::debug!(
            category = "greptile",
            %error,
            "Renewed Greptile token could not be saved"
        );
    }
    resolved.credential = refreshed;
    Ok(Some(resolved))
}

/// Testable variant of [`resolve`] taking an explicit environment value.
pub fn resolve_with_env(
    store: Store,
    directory: &Path,
    env_key: Option<&str>,
) -> Result<Option<ResolvedCredential>> {
    if let Some(raw) = env_key.map(str::trim).filter(|s| !s.is_empty()) {
        let token = validate_token(raw)?;
        return Ok(Some(ResolvedCredential {
            source: Source::Environment,
            credential: SavedCredential::ApiKey {
                token,
                organization: None,
                label: Some(ENV_API_KEY.to_owned()),
            },
        }));
    }
    let Some(saved) = read_saved(store, directory)? else {
        return Ok(None);
    };
    Ok(Some(ResolvedCredential {
        source: saved.source(),
        credential: saved,
    }))
}
