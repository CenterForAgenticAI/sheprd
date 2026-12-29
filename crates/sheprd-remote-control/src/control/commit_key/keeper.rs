//! Where a computer keeps the seed so that a copied file is worth nothing.
//! On a Mac, the Keychain. On Linux, a file sealed by the computer's TPM and
//! its system key together (`systemd-creds --user`), which opens on this
//! computer and for this user alone, after a restart and with nobody logged
//! in; without a TPM, the desktop's keyring that Sheprd's sign-ins use
//! (`sheprd_credentials`), as long as it is unlocked. Nothing here ever
//! prompts for its password, as nobody may be there. None of these stops a
//! program that runs as the person from asking.

use secrecy::SecretString;
use sheprd_client::link::ops::Protection;
use std::{
    io::{self, Write as _},
    path::Path,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("could not reach the sealed signing key")]
    Io(#[from] io::Error),
    #[error("the system's keychain refused the signing key")]
    Keyring(#[from] sheprd_credentials::Error),
    #[error(
        "this computer's keyring, which holds the signing key, is locked; it unlocks when the person logs in there"
    )]
    Locked,
    #[error("the system could not seal or open the signing key")]
    Sealing,
    #[error("the system took too long to seal or open the signing key")]
    Slow,
    #[error("this computer has no protected place for a signing key")]
    Unsupported,
    // keep-sorted end
}

/// Keeps one seed for the folder it is given.
pub trait Keeper {
    /// What would protect a seed here, tried rather than assumed.
    fn can(&self, dir: &Path) -> Option<Protection>;
    fn save(&self, dir: &Path, seed: &SecretString) -> Result<Protection, Error>;
    fn read(&self, dir: &Path) -> Result<Option<SecretString>, Error>;
    fn forget(&self, dir: &Path) -> Result<(), Error>;
}

impl<T: Keeper + ?Sized> Keeper for std::sync::Arc<T> {
    fn can(&self, dir: &Path) -> Option<Protection> {
        (**self).can(dir)
    }
    fn save(&self, dir: &Path, seed: &SecretString) -> Result<Protection, Error> {
        (**self).save(dir, seed)
    }
    fn read(&self, dir: &Path) -> Result<Option<SecretString>, Error> {
        (**self).read(dir)
    }
    fn forget(&self, dir: &Path) -> Result<(), Error> {
        (**self).forget(dir)
    }
}

/// This computer's own store.
#[derive(Clone, Copy, Debug)]
pub enum System {
    /// The original, which the app offers to other computers. In a Mac's
    /// Keychain only the app may read it without asking.
    App,
    /// The copy this computer's agents sign with.
    Agents,
}

const SERVICE: &str = "org.sheprd.commit-key";
const LABEL: &str = "Sheprd commit signing key";

impl System {
    /// Its entry in the keyring.
    fn account(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Agents => "agents",
        }
    }
}

/// Writes whole or not at all, readable by this user only.
pub(super) fn replace(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(dir.join(name)).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{
        Error, Keeper, LABEL, Path, Protection, SERVICE, SecretString, System, io, replace,
    };
    use secrecy::ExposeSecret as _;
    use sheprd_client::commit_key;
    use sheprd_credentials::{keyring_read, keyring_save, keyring_unlocked};
    use std::{
        fs,
        io::{Read as _, Write as _},
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };

    const FILE: &str = "agent-key.sealed";
    /// Binds a sealed file to its use.
    const NAME: &str = "--name=sheprd-commit-key";
    /// A TPM takes about a second.
    const LIMIT: Duration = Duration::from_secs(15);
    const MAX_OUTPUT: u64 = 64 * 1024;

    /// `systemd-creds VERB`, from `input` to its output.
    fn creds(args: &[&str], input: &[u8]) -> Result<Vec<u8>, Error> {
        let mut child = sheprd_client::new_command("systemd-creds")
            .args(["--user", "--no-ask-password", NAME])
            .args(args)
            .args(["-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Both are far below a pipe's size, so neither side waits.
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input)?;
        }
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > LIMIT {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Slow);
            }
            thread::sleep(Duration::from_millis(10));
        };
        let mut output = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            stdout.take(MAX_OUTPUT).read_to_end(&mut output)?;
        }
        status.success().then_some(output).ok_or(Error::Sealing)
    }

    /// Asked for by name: left to choose, it would do without a TPM, whose
    /// absence leaves the system key on the same disk as the sealed file.
    fn seal(secret: &[u8]) -> Result<Vec<u8>, Error> {
        creds(&["--with-key=host+tpm2", "encrypt"], secret)
    }

    /// Whether the record says the keyring has the seed: it may be locked.
    fn in_keyring(dir: &Path) -> bool {
        matches!(commit_key::held(dir), Ok(Some(held)) if held.protection == Some(Protection::Keyring))
    }

    fn remove_sealed(dir: &Path) -> Result<(), Error> {
        match fs::remove_file(dir.join(FILE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    impl System {
        fn remove_from_keyring(self, dir: &Path) -> Result<(), Error> {
            if !in_keyring(dir) {
                return Ok(());
            }
            if !keyring_unlocked() {
                return Err(Error::Locked);
            }
            Ok(keyring_save(SERVICE, LABEL, None, self.account())?)
        }
    }

    impl Keeper for System {
        fn can(&self, _: &Path) -> Option<Protection> {
            let sealed = seal(b"probe").and_then(|sealed| creds(&["decrypt"], &sealed));
            if sealed.is_ok_and(|opened| opened == b"probe") {
                return Some(Protection::Tpm);
            }
            keyring_unlocked().then_some(Protection::Keyring)
        }

        fn save(&self, dir: &Path, seed: &SecretString) -> Result<Protection, Error> {
            if let Ok(sealed) = seal(seed.expose_secret().as_bytes()) {
                self.remove_from_keyring(dir)?;
                replace(dir, FILE, &sealed)?;
                return Ok(Protection::Tpm);
            }
            if !keyring_unlocked() {
                return Err(if in_keyring(dir) {
                    Error::Locked
                } else {
                    Error::Unsupported
                });
            }
            keyring_save(SERVICE, LABEL, Some(seed), self.account())?;
            remove_sealed(dir)?;
            Ok(Protection::Keyring)
        }

        fn read(&self, dir: &Path) -> Result<Option<SecretString>, Error> {
            if in_keyring(dir) {
                if !keyring_unlocked() {
                    return Err(Error::Locked);
                }
                return Ok(keyring_read(SERVICE, self.account())?);
            }
            let sealed = match fs::read(dir.join(FILE)) {
                Ok(sealed) => sealed,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            let opened = creds(&["decrypt"], &sealed)?;
            let text = String::from_utf8(opened).map_err(|_| Error::Sealing)?;
            Ok(Some(SecretString::from(text)))
        }

        fn forget(&self, dir: &Path) -> Result<(), Error> {
            self.remove_from_keyring(dir)?;
            remove_sealed(dir)
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod keyring {
    use super::{Error, Keeper, LABEL, Path, Protection, SERVICE, SecretString, System};
    use sheprd_credentials::{KEYRING, keyring_read, keyring_save};

    const PROBE: &str = "probe";

    impl System {
        fn protection(self) -> Option<Protection> {
            match self {
                _ if !KEYRING => None,
                _ if cfg!(target_os = "macos") => Some(Protection::Keychain),
                // Chats on Windows do not sign (`sheprd-acp`'s `signing`).
                Self::App if cfg!(windows) => Some(Protection::CredentialManager),
                _ => None,
            }
        }
    }

    impl Keeper for System {
        /// Over SSH a Mac's Keychain may be locked, which only trying tells.
        fn can(&self, _: &Path) -> Option<Protection> {
            let protection = self.protection()?;
            let probe = SecretString::from(PROBE);
            keyring_save(SERVICE, LABEL, Some(&probe), PROBE).ok()?;
            let read = keyring_read(SERVICE, PROBE).ok().flatten();
            keyring_save(SERVICE, LABEL, None, PROBE).ok()?;
            read.map(|_| protection)
        }

        fn save(&self, _: &Path, seed: &SecretString) -> Result<Protection, Error> {
            let protection = self.protection().ok_or(Error::Unsupported)?;
            keyring_save(SERVICE, LABEL, Some(seed), self.account())?;
            Ok(protection)
        }

        fn read(&self, _: &Path) -> Result<Option<SecretString>, Error> {
            if self.protection().is_none() {
                return Ok(None);
            }
            Ok(keyring_read(SERVICE, self.account())?)
        }

        fn forget(&self, _: &Path) -> Result<(), Error> {
            if self.protection().is_some() {
                keyring_save(SERVICE, LABEL, None, self.account())?;
            }
            Ok(())
        }
    }
}
