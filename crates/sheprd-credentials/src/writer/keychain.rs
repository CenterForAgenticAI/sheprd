//! `keychain:NAME`: the host's credential store under a Sheprd agent
//! service, or the private file store in `credentials_dir`, never inside
//! the project.

use super::{Error, SecretValue, confined::ensure_private_dir};
use crate::Store;
use secrecy::{ExposeSecret as _, SecretString};
use std::{ffi::CString, path::Path};

/// What the receipt calls `store`.
pub(super) fn backend(store: Store) -> &'static str {
    match store {
        Store::Keyring => "system keychain",
        Store::File => "Sheprd private credentials store",
        Store::Environment => "credentials store",
    }
}

/// Saves `secret` as `key` under `service`, or removes it when `None`.
pub(super) fn save(
    credentials_dir: &Path,
    store: Store,
    service: &str,
    key: &str,
    secret: Option<&SecretValue>,
) -> Result<(), Error> {
    match store {
        Store::Keyring => {
            let keyring_service = format!("sheprd.agent.{service}");
            let label = format!("Sheprd agent secret ({service}/{key})");
            crate::keyring_save(
                &keyring_service,
                &label,
                secret.map(SecretValue::as_secret),
                key,
            )?;
            Ok(())
        }
        Store::File => {
            ensure_private_dir(credentials_dir)?;
            let name = CString::new(format!("agent-{service}-{key}"))
                .map_err(|_| Error::InvalidDestination)?;
            crate::file::store_checked(
                credentials_dir,
                &name,
                secret.map(SecretValue::as_secret),
                true,
                validate_secret_len,
            )?;
            Ok(())
        }
        Store::Environment => Err(Error::Credentials(crate::Error::Unsupported)),
    }
}

fn validate_secret_len(value: &SecretString) -> Result<(), Error> {
    let bytes = value.expose_secret().len();
    if bytes == 0 {
        return Err(Error::EmptySecret);
    }
    if bytes > crate::LIMIT {
        return Err(Error::SecretTooLarge {
            limit: crate::LIMIT,
        });
    }
    Ok(())
}
