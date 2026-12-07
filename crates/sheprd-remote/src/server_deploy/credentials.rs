//! Secure storage of DigitalOcean credentials (OAuth tokens or Personal Access
//! Token) using `sheprd-credentials` (macOS Keychain, Linux Secret Service,
//! Windows Credential Manager, or 0600 private file).

use super::{
    error::Error,
    oauth::{OAuthClient, OAuthTokens, unix_now},
};
use crate::credentials::{self, Entry, Store};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::ffi::CStr;

const SERVICE: &str = "so.pen.sheprd.digitalocean";
const ACCOUNT: &str = "api-token";
const LABEL: &str = "Sheprd DigitalOcean credentials";
const FILE: &CStr = c"digitalocean-token";
const MAX_TOKEN_LEN: usize = 512;
const MAX_STORED_LEN: usize = 8192;

/// Stored DigitalOcean authentication: either OAuth tokens (preferred) or a
/// pasted Personal Access Token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StoredAuth {
    OAuth(OAuthTokens),
    PersonalToken { token: String },
}

impl StoredAuth {
    pub fn bearer(&self) -> &str {
        match self {
            Self::OAuth(tokens) => &tokens.access_token,
            Self::PersonalToken { token } => token,
        }
    }

    pub fn is_oauth(&self) -> bool {
        matches!(self, Self::OAuth(_))
    }
}

fn entry() -> Entry {
    Entry {
        service: SERVICE,
        account: ACCOUNT,
        label: LABEL,
        file: FILE,
        validate: validate_stored_secret,
    }
}

pub fn validate_token(raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_TOKEN_LEN
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(Error::InvalidToken);
    }
    Ok(trimmed.to_owned())
}

fn parse_stored(raw: &str) -> Result<StoredAuth, Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_STORED_LEN {
        return Err(Error::InvalidToken);
    }
    if trimmed.starts_with('{') {
        let parsed: StoredAuth = serde_json::from_str(trimmed).map_err(|_| Error::InvalidToken)?;
        validate_token(parsed.bearer())?;
        Ok(parsed)
    } else {
        Ok(StoredAuth::PersonalToken {
            token: validate_token(trimmed)?,
        })
    }
}

fn validate_stored_secret(secret: &SecretString) -> crate::Result<()> {
    parse_stored(secret.expose_secret())
        .map(|_| ())
        .map_err(Into::into)
}

/// Reads the saved DigitalOcean credential (OAuth or PAT). Blocking.
pub fn load_auth() -> crate::Result<Option<StoredAuth>> {
    let store = Store::for_policy(false);
    let Some(secret) = credentials::read_entry(store, &entry())? else {
        return Ok(None);
    };
    Ok(Some(parse_stored(secret.expose_secret())?))
}

/// Saves or removes (`None`) the DigitalOcean credential. Blocking.
pub fn save_auth(auth: Option<&StoredAuth>) -> crate::Result<()> {
    let store = Store::for_policy(false);
    let secret = match auth {
        Some(value) => {
            validate_token(value.bearer())?;
            let json = serde_json::to_string(value)
                .map_err(|e| crate::Error::ServerDeploy(Error::Format(e.to_string())))?;
            Some(SecretString::from(json))
        }
        None => None,
    };
    credentials::save_entry(store, &entry(), secret.as_ref())
}

/// Resolves a fresh bearer token from stored credentials, silently refreshing
/// OAuth tokens when close to expiry and saving rotated refresh tokens.
pub fn resolve_bearer_token(oauth: &OAuthClient) -> crate::Result<Option<(StoredAuth, String)>> {
    let Some(auth) = load_auth()? else {
        return Ok(None);
    };
    match &auth {
        StoredAuth::PersonalToken { token } => Ok(Some((auth.clone(), token.clone()))),
        StoredAuth::OAuth(tokens) => {
            if tokens.is_expiring(unix_now())
                && let Some(refresh) = tokens.refresh_token.as_deref()
            {
                let refreshed = oauth.refresh(&tokens.client_id, refresh)?;
                let bearer = refreshed.access_token.clone();
                let updated = StoredAuth::OAuth(refreshed);
                save_auth(Some(&updated))?;
                return Ok(Some((updated, bearer)));
            }
            Ok(Some((auth.clone(), tokens.access_token.clone())))
        }
    }
}

/// Backwards-compatible token reader returning the active bearer string.
pub fn load_token() -> crate::Result<Option<SecretString>> {
    Ok(load_auth()?.map(|auth| SecretString::from(auth.bearer().to_owned())))
}

/// Backwards-compatible Personal Access Token writer.
pub fn save_token(token: Option<&str>) -> crate::Result<()> {
    let auth = token
        .map(|raw| {
            validate_token(raw).map(|validated| StoredAuth::PersonalToken { token: validated })
        })
        .transpose()?;
    save_auth(auth.as_ref())
}
