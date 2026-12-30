//! The macOS login Keychain, used only by signed release builds: an unsigned
//! build's code identity changes on every rebuild, so macOS would ask again
//! each time.

use crate::{Error, Result, credential_bytes, quiet};
use secrecy::{ExposeSecret, SecretString};
use security_framework::{
    os::macos::keychain::SecKeychain,
    passwords::{delete_generic_password, get_generic_password, set_generic_password},
};
use std::sync::{Mutex, PoisonError};

/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;
/// `errSecInteractionNotAllowed` and `errSecInteractionRequired`: it would
/// have had to ask the person.
const WOULD_ASK: [i32; 2] = [-25308, -25315];

/// Runs `act` with the Keychain's dialogs off. macOS turns them off for the
/// whole process, and dropping its guard turns them on again, so one at a
/// time, and only for programs that never want them.
fn quietly<T>(act: impl FnOnce() -> Result<T>) -> Result<T, quiet::Error> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let _quiet = SecKeychain::disable_user_interaction().map_err(Error::KeychainRead)?;
    act().map_err(|error| match &error {
        Error::KeychainRead(inner) | Error::KeychainWrite(inner)
            if WOULD_ASK.contains(&inner.code()) =>
        {
            quiet::Error::Locked
        }
        _ => error.into(),
    })
}

pub(crate) fn read_quietly(
    service: &str,
    account: &str,
) -> Result<Option<SecretString>, quiet::Error> {
    quietly(|| read(service, account))
}

pub(crate) fn save_quietly(
    service: &str,
    _label: &str,
    token: Option<&SecretString>,
    account: &str,
) -> Result<(), quiet::Error> {
    quietly(|| save(service, account, token))
}

pub(crate) fn read(service: &str, account: &str) -> Result<Option<SecretString>> {
    match get_generic_password(service, account) {
        Ok(bytes) => credential_bytes(bytes).map(Some),
        Err(error) if error.code() == NOT_FOUND => Ok(None),
        Err(error) => Err(Error::KeychainRead(error)),
    }
}

pub(crate) fn save(service: &str, account: &str, token: Option<&SecretString>) -> Result<()> {
    let result = match token {
        Some(token) => set_generic_password(service, account, token.expose_secret().as_bytes()),
        None => delete_generic_password(service, account),
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if token.is_none() && error.code() == NOT_FOUND => Ok(()),
        Err(error) => Err(Error::KeychainWrite(error)),
    }
}
