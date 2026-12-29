//! The key a person's agents sign commits with (`docs/remote-signing-plan.md`,
//! A key of the agents' own): an Ed25519 seed that only ever rests in the
//! system's protected store ([`Keeper`]) and is used in this process's
//! memory, never written to a file as it is.
//!
//! The app keeps the original and offers it to computers whose own store
//! protects it as well; the rest learn its public half alone, and their
//! commits go unsigned. On each computer the latest change wins. Everything
//! here blocks.

mod keeper;

pub use keeper::{Error as KeeperError, Keeper, System};

use super::signing::sshsig;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer as _, SigningKey};
use secrecy::{ExposeSecret as _, SecretString};
use sheprd_client::{
    commit_key::{self, RECORD},
    link::ops::{CommitKeyHeld, CommitKeyOffer, CommitKeyStanding},
    private_file,
};
use std::{fs::File, io, path::PathBuf};
use zeroize::Zeroizing;

const LOCK: &str = "agent.lock";
/// The longest name a key carries.
const MAX_COMMENT: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("could not save the agents' signing key")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Keeper(#[from] keeper::Error),
    #[error("that is not an Ed25519 signing key")]
    NotAKey,
    #[error(transparent)]
    Private(#[from] private_file::Error),
    #[error("could not make a random key")]
    Random(#[source] getrandom::Error),
    #[error(transparent)]
    Record(#[from] commit_key::Error),
    #[error("could not write the record of the signing key")]
    Encode(#[from] serde_json::Error),
    #[error(
        "this computer has no protected place for the key: it needs the Keychain on a Mac, or a TPM or an unlocked desktop keyring on Linux"
    )]
    Unprotected,
    // keep-sorted end
}

/// One copy of the key: its record in a folder, its seed with a keeper.
pub struct Store<K> {
    dir: PathBuf,
    keeper: K,
}

impl<K: Keeper> Store<K> {
    pub fn new(dir: PathBuf, keeper: K) -> Self {
        Self { dir, keeper }
    }

    /// What it holds, by the record alone.
    pub fn held(&self) -> Result<Option<CommitKeyHeld>, Error> {
        Ok(commit_key::held(&self.dir)?)
    }

    /// What it holds and can still use, and what would protect a key here.
    pub fn standing(&self) -> Result<CommitKeyStanding, Error> {
        let held = self.usable()?;
        // One that opens is the proof; trying again would cost a TPM's second.
        let can = held
            .as_ref()
            .and_then(|held| held.protection)
            .or_else(|| self.keeper.can(&self.dir));
        Ok(CommitKeyStanding { held, can })
    }

    /// Makes a new key named `comment`, in place of any before it.
    pub fn create(&self, comment: &str, now_ms: u64) -> Result<CommitKeyHeld, Error> {
        let _lock = self.lock()?;
        if self.keeper.can(&self.dir).is_none() {
            return Err(Error::Unprotected);
        }
        let mut seed = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *seed).map_err(Error::Random)?;
        let comment: String = comment
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_COMMENT)
            .collect();
        let public = sshsig::ed25519_public(&SigningKey::from_bytes(&seed), &comment);
        let updated_ms = self.later(now_ms)?;
        self.keep(updated_ms, Some(public), Some(&encoded(&seed)))
    }

    /// Forgets the key, remembering when.
    pub fn remove(&self, now_ms: u64) -> Result<CommitKeyHeld, Error> {
        let _lock = self.lock()?;
        let updated_ms = self.later(now_ms)?;
        self.keep(updated_ms, None, None)
    }

    /// The seed, to offer a computer that protects it.
    pub fn seed(&self) -> Result<Option<SecretString>, Error> {
        Ok(self.keeper.read(&self.dir)?)
    }

    /// Takes `offer` when it is later than what this holds, or brings the
    /// seed this lacks; answers what it holds then. An offer from a clock
    /// ahead of this one counts as made now.
    pub fn take(&self, offer: &CommitKeyOffer, now_ms: u64) -> Result<CommitKeyHeld, Error> {
        if let Some(public) = &offer.public
            && !sshsig::is_ed25519_public(public)
        {
            return Err(Error::NotAKey);
        }
        if let Some(seed) = &offer.seed {
            let key = decoded(seed).ok_or(Error::NotAKey)?;
            let named = sshsig::ed25519_public(&key, "");
            let same = |public: &String| public.starts_with(named.trim_end());
            if !offer.public.as_ref().is_some_and(same) {
                return Err(Error::NotAKey);
            }
        }
        let _lock = self.lock()?;
        let before = self.usable()?;
        let updated_ms = offer.updated_ms.min(self.later(now_ms)?);
        if let Some(before) = before {
            let lacks = before.protection.is_none() && offer.seed.is_some();
            let completes = lacks && before.public == offer.public;
            if before.updated_ms >= updated_ms && !completes {
                return Ok(before);
            }
        }
        let seed = offer.seed.as_deref().map(SecretString::from);
        self.keep(updated_ms, offer.public.clone(), seed.as_ref())
    }

    /// `object` signed for Git, or `None` when this computer does not hold
    /// the key itself.
    pub fn sign(&self, object: &[u8]) -> Result<Option<String>, Error> {
        if !self.held()?.is_some_and(|held| held.protection.is_some()) {
            return Ok(None);
        }
        let Some(seed) = self.seed()? else {
            return Ok(None);
        };
        let key = decoded(seed.expose_secret()).ok_or(Error::NotAKey)?;
        let signature = key.sign(&sshsig::signed_data(object));
        Ok(Some(sshsig::ed25519_armored(&key, &signature.to_bytes())))
    }

    /// What it holds. A key the keeper can no longer open, such as after a
    /// TPM was cleared, counts as never held, so that it is offered again. A
    /// keyring that is only locked still holds it.
    fn usable(&self) -> Result<Option<CommitKeyHeld>, Error> {
        let Some(held) = self.held()? else {
            return Ok(None);
        };
        let opens = held.protection.is_none()
            || match self.keeper.read(&self.dir) {
                Ok(Some(seed)) => decoded(seed.expose_secret()).is_some(),
                Err(KeeperError::Locked) => true,
                Ok(None) | Err(_) => false,
            };
        Ok(opens.then_some(held))
    }

    fn keep(
        &self,
        updated_ms: u64,
        public: Option<String>,
        seed: Option<&SecretString>,
    ) -> Result<CommitKeyHeld, Error> {
        let protection = match seed {
            Some(seed) if self.keeper.can(&self.dir).is_some() => {
                Some(self.keeper.save(&self.dir, seed)?)
            }
            _ => {
                self.keeper.forget(&self.dir)?;
                None
            }
        };
        let held = CommitKeyHeld {
            updated_ms,
            public,
            protection,
        };
        keeper::replace(&self.dir, RECORD, &serde_json::to_vec(&held)?)?;
        Ok(held)
    }

    /// A time after what this holds, however this clock runs.
    fn later(&self, now_ms: u64) -> Result<u64, Error> {
        let before = self.held()?.map_or(0, |held| held.updated_ms);
        Ok(now_ms.max(before.saturating_add(1)))
    }

    /// Makes the folder and holds its lock until dropped.
    fn lock(&self) -> Result<File, Error> {
        let path = self.dir.join(LOCK);
        private_file::prepare(&path)?;
        let file = File::options().write(true).open(path)?;
        file.lock()?;
        Ok(file)
    }
}

fn encoded(seed: &[u8; 32]) -> SecretString {
    SecretString::from(STANDARD.encode(seed))
}

fn decoded(seed: &str) -> Option<SigningKey> {
    let bytes = Zeroizing::new(STANDARD.decode(seed).ok()?);
    let seed: &[u8; 32] = bytes.as_slice().try_into().ok()?;
    Some(SigningKey::from_bytes(seed))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
