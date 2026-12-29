//! The keyring for callers that run with nobody there. Nothing here prompts:
//! a keyring that is locked, or not running, is [`Error::Locked`].

#[cfg(target_os = "macos")]
use crate::keychain as backend;
use crate::sealed;
#[cfg(target_os = "linux")]
use crate::secret_service::quiet as backend;
use secrecy::SecretString;

/// Why the keyring did not do as asked, without asking anyone.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Keyring(#[from] crate::Error),
    #[error("The keyring is locked or not running.")]
    Locked,
}

/// Whether the person's session has the keyring unlocked now.
#[cfg(target_os = "linux")]
pub fn unlocked() -> bool {
    !sealed() && backend::unlocked()
}

/// The entry `account` under `service`, or `None` when nothing is saved.
pub fn read(service: &str, account: &str) -> Result<Option<SecretString>, Error> {
    if sealed() {
        return Ok(None);
    }
    backend::read_quietly(service, account)
}

/// Saves `token`, shown as `label` where the keyring shows one, or removes
/// it when it is `None`.
pub fn save(
    service: &str,
    label: &str,
    token: Option<&SecretString>,
    account: &str,
) -> Result<(), Error> {
    if sealed() {
        return Err(crate::Error::Policy.into());
    }
    backend::save_quietly(service, label, token, account)
}
