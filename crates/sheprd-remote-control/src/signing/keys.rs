//! `STATE_DIR/signing/keys.json`: each enrolled device's public signing
//! key. The file exists only while a device can sign, which is how
//! `sheprd-acp` knows whether to point a new chat's Git at the helper.

use crate::control::DeviceId;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::VerifyingKey;
use sheprd_client::commit_key::DEVICES;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    // keep-sorted start
    #[error("could not make the signing folder")]
    Folder(#[source] io::Error),
    #[error("could not forget this device's signing key")]
    Forget(#[source] io::Error),
    #[error("could not save this device's signing key")]
    Save(#[from] crate::app::Error),
    // keep-sorted end
}

pub(super) struct Keys {
    dir: PathBuf,
    keys: BTreeMap<String, VerifyingKey>,
}

/// A P-256 point, SEC1 uncompressed, base64url.
pub(super) fn point(text: &str) -> Option<VerifyingKey> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    (bytes.len() == 65)
        .then(|| VerifyingKey::from_sec1_bytes(&bytes).ok())
        .flatten()
}

impl Keys {
    /// An unreadable file is no key: its devices enroll again.
    pub(super) fn load(dir: &Path) -> Self {
        let saved: BTreeMap<String, String> = fs::read(dir.join(DEVICES))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            dir: dir.to_owned(),
            keys: saved
                .into_iter()
                .filter_map(|(device, key)| Some((device, point(&key)?)))
                .collect(),
        }
    }

    pub(super) fn get(&self, device: &DeviceId) -> Option<&VerifyingKey> {
        self.keys.get(&device.0)
    }

    pub(super) fn set(&mut self, device: &DeviceId, key: &VerifyingKey) -> Result<(), Error> {
        let mut keys = self.keys.clone();
        keys.insert(device.0.clone(), *key);
        self.replace(keys)
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&DeviceId) -> bool) -> Result<(), Error> {
        let mut keys = self.keys.clone();
        keys.retain(|device, _| keep(&DeviceId(device.clone())));
        if keys.len() == self.keys.len() {
            return Ok(());
        }
        self.replace(keys)
    }

    /// The file first: a key that could not be saved is not used.
    fn replace(&mut self, keys: BTreeMap<String, VerifyingKey>) -> Result<(), Error> {
        let file = self.dir.join(DEVICES);
        if keys.is_empty() {
            match fs::remove_file(&file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(Error::Forget(error));
                }
                _ => {}
            }
        } else {
            private_dir(&self.dir).map_err(Error::Folder)?;
            let saved: BTreeMap<&String, String> = keys
                .iter()
                .map(|(device, key)| {
                    let point = key.to_sec1_point(false);
                    (device, URL_SAFE_NO_PAD.encode(point.as_bytes()))
                })
                .collect();
            crate::app::edited::save(&file, &saved)?;
        }
        self.keys = keys;
        Ok(())
    }
}

fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}
