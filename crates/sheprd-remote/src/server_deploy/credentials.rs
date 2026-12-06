//! Secure storage of the user's DigitalOcean API token using
//! `sheprd-credentials` (macOS Keychain, Linux Secret Service, Windows
//! Credential Manager, or 0600 private file).

use super::error::Error;
use crate::credentials::{self, Entry, Store};
use secrecy::{ExposeSecret, SecretString};
use std::ffi::CStr;

const SERVICE: &str = "so.pen.sheprd.digitalocean";
const ACCOUNT: &str = "api-token";
const LABEL: &str = "Sheprd DigitalOcean API token";
const FILE: &CStr = c"digitalocean-token";
const MAX_TOKEN_LEN: usize = 512;

fn entry() -> Entry {
    Entry {
        service: SERVICE,
        account: ACCOUNT,
        label: LABEL,
        file: FILE,
        validate: validate_secret,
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

fn validate_secret(secret: &SecretString) -> crate::Result<()> {
    validate_token(secret.expose_secret())
        .map(|_| ())
        .map_err(Into::into)
}

/// Reads the saved DigitalOcean API token from the system credential store.
/// Blocking: call from a background worker.
pub fn load_token() -> crate::Result<Option<SecretString>> {
    let store = Store::for_policy(false);
    credentials::read_entry(store, &entry())
}

/// Saves or removes (`None`) the DigitalOcean API token in the system
/// credential store. Blocking: call from a background worker.
pub fn save_token(token: Option<&str>) -> crate::Result<()> {
    let store = Store::for_policy(false);
    let validated = token
        .map(|raw| validate_token(raw).map(SecretString::from))
        .transpose()?;
    credentials::save_entry(store, &entry(), validated.as_ref())
}
