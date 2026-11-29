//! What a web share keeps in the daemon's private state directory, each
//! file 0600 under `web-share/`:
//!
//! - `share.json`: the share label, chosen once at random and kept, so an
//!   installed web app keeps its origin.
//! - `account-HASH.json`: the ACME account's credentials, one per CA
//!   directory, so moving from staging to production makes a new one.
//! - `certificate.pem` and `key.pem`: the wildcard for `*.HOST.ZONE` and its
//!   key, which never leave this computer.

use super::{Error, Result, TlsCertificate};
use crate::auth::devices::write_private;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DIRECTORY: &str = "web-share";
/// The share label's length: 50 bits of base32, enough that it cannot be
/// guessed and short enough to read out.
pub(crate) const LABEL_LEN: usize = 10;
const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

#[derive(Debug, Deserialize, Serialize)]
struct Share {
    label: String,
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
        let path = self.path("share.json");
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
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(directory.as_bytes());
        let hash: String = digest[..6]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        self.path(&format!("account-{hash}.json"))
    }

    /// The kept certificate, when there is one that parses. Blocking.
    pub(crate) fn certificate(&self) -> Option<TlsCertificate> {
        let chain = fs::read_to_string(self.path("certificate.pem")).ok()?;
        let key = fs::read_to_string(self.path("key.pem")).ok()?;
        TlsCertificate::from_pem(&chain, &key).ok()
    }

    /// Keeps a new certificate and its key, the key first, so a crash
    /// between leaves the old pair or a key with no certificate, never a
    /// certificate with the wrong key. Blocking.
    pub(crate) fn keep_certificate(&self, chain: &str, key: &str) -> Result<()> {
        write_private(&self.path("key.pem"), key.as_bytes())?;
        write_private(&self.path("certificate.pem"), chain.as_bytes())?;
        Ok(())
    }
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
