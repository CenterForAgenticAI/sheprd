//! What a web share keeps in the daemon's private state directory, each
//! file 0600 under `web-share/`:
//!
//! - `share.json`: the share label, chosen once at random and kept, so an
//!   installed web app keeps its origin.
//! - `hooks.json`: the hooks label (`docs/webhooks-plan.md`), chosen and
//!   kept the same way, so a webhook's URL survives restarts.
//! - `hooks-relay.json`: the secret behind this computer's webhooks address
//!   on a relay that takes them at its own name, kept for the same reason.
//! - `account-HASH.json`: the ACME account's credentials, one per CA
//!   directory, so moving from staging to production makes a new one.
//! - `certificate-HASH.pem`: the wildcard for `*.HOST.ZONE` and its key, one
//!   per CA directory so moving from staging to production gets a new one,
//!   never leaving this computer, in one file so they are replaced together.
//! - `known-serials.json`: normalized hex serial numbers of certificates this
//!   computer requested, so the Certificate Transparency watcher (`ct`) knows
//!   its own renewals and flags any certificate issued without it.

use super::{Error, Result, TlsCertificate, ct};
use crate::auth::devices::write_private;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

const DIRECTORY: &str = "web-share";
/// Most recent certificate serials kept for Certificate Transparency matching.
const MAX_KNOWN_SERIALS: usize = 64;
/// The share label's length: 50 bits of base32, enough that it cannot be
/// guessed and short enough to read out.
pub(crate) const LABEL_LEN: usize = 10;
const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

#[derive(Debug, Deserialize, Serialize)]
struct Share {
    label: String,
}

#[derive(Deserialize, Serialize)]
struct HooksSecret {
    secret: String,
}

/// The files of one computer's web share.
#[derive(Clone, Debug)]
pub(crate) struct Store {
    directory: PathBuf,
}

impl Store {
    pub(crate) fn new(state_dir: &Path) -> Self {
        Self {
            directory: state_dir.join(DIRECTORY),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.join(name)
    }

    /// The kept share label, or a new random one, kept. Blocking.
    pub(crate) fn label(&self) -> Result<String> {
        self.label_in("share.json")
    }

    /// The kept hooks label, or a new random one, kept. Blocking.
    pub(crate) fn hooks_label(&self) -> Result<String> {
        self.label_in("hooks.json")
    }

    /// The kept secret behind the relay webhooks addresses, or a new random
    /// one, kept. Blocking.
    pub(crate) fn hooks_secret(&self) -> Result<[u8; 32]> {
        let path = self.path("hooks-relay.json");
        let kept = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<HooksSecret>(&bytes).ok())
            .and_then(|kept| URL_SAFE_NO_PAD.decode(kept.secret).ok()?.try_into().ok());
        if let Some(secret) = kept {
            return Ok(secret);
        }
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(Error::Random)?;
        let json = serde_json::to_vec(&HooksSecret {
            secret: URL_SAFE_NO_PAD.encode(secret),
        })
        .map_err(Error::Json)?;
        write_private(&path, &json)?;
        Ok(secret)
    }

    fn label_in(&self, file: &str) -> Result<String> {
        let path = self.path(file);
        if let Some(share) = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Share>(&bytes).ok())
            .filter(|share| valid_label(&share.label))
        {
            return Ok(share.label);
        }
        let label = random_label()?;
        let json = serde_json::to_vec(&Share {
            label: label.clone(),
        })
        .map_err(Error::Json)?;
        write_private(&path, &json)?;
        Ok(label)
    }

    /// The ACME account at `directory`, when one was made. Blocking.
    pub(crate) fn account(&self, directory: &str) -> Option<instant_acme::AccountCredentials> {
        let bytes = fs::read(self.account_path(directory)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Keeps the ACME account at `directory`. Blocking.
    pub(crate) fn keep_account(
        &self,
        directory: &str,
        account: &instant_acme::AccountCredentials,
    ) -> Result<()> {
        let json = serde_json::to_vec(account).map_err(Error::Json)?;
        write_private(&self.account_path(directory), &json)?;
        Ok(())
    }

    fn account_path(&self, directory: &str) -> PathBuf {
        self.path(&format!("account-{}.json", directory_hash(directory)))
    }

    fn certificate_path(&self, directory: &str) -> PathBuf {
        self.path(&format!("certificate-{}.pem", directory_hash(directory)))
    }

    /// The kept certificate for `directory`, when there is one that parses.
    /// Blocking.
    pub(crate) fn certificate(&self, directory: &str) -> Option<TlsCertificate> {
        let pair = fs::read_to_string(self.certificate_path(directory)).ok()?;
        TlsCertificate::from_pem(&pair, &pair).ok()
    }

    /// Keeps a new certificate and its key for `directory` in one file,
    /// replaced in one rename, so a crash leaves the old pair or the new,
    /// never a mix. Blocking.
    pub(crate) fn keep_certificate(&self, directory: &str, chain: &str, key: &str) -> Result<()> {
        let pair = format!("{}\n{}", key.trim_end(), chain);
        write_private(&self.certificate_path(directory), pair.as_bytes())?;
        Ok(())
    }

    /// Normalized hex serial numbers of certificates this computer requested.
    /// Blocking.
    pub(crate) fn known_serials(&self) -> HashSet<String> {
        self.read_serial_list().into_iter().collect()
    }

    /// Records `serial` as requested by this computer, keeping at most
    /// [`MAX_KNOWN_SERIALS`] most recent entries. Blocking.
    pub(crate) fn record_serial(&self, serial: &str) -> Result<()> {
        let Some(normalized) = ct::normalize_serial_str(serial) else {
            return Ok(());
        };
        let mut serials = self.read_serial_list();
        if serials.iter().any(|existing| existing == &normalized) {
            return Ok(());
        }
        serials.push(normalized);
        if serials.len() > MAX_KNOWN_SERIALS {
            let excess = serials.len() - MAX_KNOWN_SERIALS;
            serials.drain(..excess);
        }
        let json = serde_json::to_vec(&serials).map_err(Error::Json)?;
        write_private(&self.path("known-serials.json"), &json)?;
        Ok(())
    }

    fn read_serial_list(&self) -> Vec<String> {
        fs::read(self.path("known-serials.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
            .map(|list| {
                list.into_iter()
                    .filter_map(|serial| ct::normalize_serial_str(&serial))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn directory_hash(directory: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(directory.as_bytes());
    digest[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `label` is one this module makes.
pub(crate) fn valid_label(label: &str) -> bool {
    label.len() == LABEL_LEN && label.bytes().all(|byte| BASE32.contains(&byte))
}

fn random_label() -> Result<String> {
    let mut bytes = [0u8; LABEL_LEN];
    getrandom::fill(&mut bytes).map_err(Error::Random)?;
    Ok(bytes
        .iter()
        .map(|byte| char::from(BASE32[usize::from(byte & 31)]))
        .collect())
}
