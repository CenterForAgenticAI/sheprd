//! The secret bytes the writer carries, and the key names it accepts.

use super::Error;
use secrecy::{ExposeSecret as _, SecretString};
use std::fmt;

/// The longest key name, in bytes.
pub const MAX_KEY: usize = 128;

/// Secret bytes that never appear in `Debug` output and are zeroized on drop:
/// non-blank text of at most [`crate::LIMIT`] bytes.
#[derive(Clone)]
pub struct SecretValue(SecretString);

impl SecretValue {
    pub fn new(value: String) -> Result<Self, Error> {
        Self::from_secret(SecretString::from(value))
    }

    /// Takes a value already wrapped where it was read.
    pub fn from_secret(value: SecretString) -> Result<Self, Error> {
        let text = value.expose_secret();
        if text.trim().is_empty() {
            return Err(Error::EmptySecret);
        }
        if text.len() > crate::LIMIT {
            return Err(Error::SecretTooLarge {
                limit: crate::LIMIT,
            });
        }
        Ok(Self(value))
    }

    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }

    pub fn as_secret(&self) -> &SecretString {
        &self.0
    }

    pub fn byte_len(&self) -> usize {
        self.0.expose_secret().len()
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(\"[REDACTED]\")")
    }
}

/// Validates an environment variable key (`[A-Za-z_][A-Za-z0-9_]*`, at most
/// [`MAX_KEY`] bytes).
pub fn validate_key(key: &str) -> Result<(), Error> {
    if key.is_empty() || key.len() > MAX_KEY {
        return Err(Error::InvalidKey);
    }
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return Err(Error::InvalidKey);
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return Err(Error::InvalidKey);
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(Error::InvalidKey);
    }
    Ok(())
}
