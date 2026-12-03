//! The iOS apps a relay pushes for, each with its own APNs topic, team, and
//! key, from `apns/config.json` in the secrets directory.
//!
//! One app, as relays before several apps were read it, with the key in
//! `apns/AuthKey.p8`:
//!
//! ```json
//! { "team_id": "ABCDE12345", "key_id": "XYZ9876543",
//!   "topic": "com.example.notes", "sandbox": false }
//! ```
//!
//! Or a list, each app naming its `.p8` key file in `apns/` (`AuthKey.p8`
//! when it names none), so apps may have keys of their own or share one:
//!
//! ```json
//! { "apps": [
//!   { "team_id": "ABCDE12345", "key_id": "XYZ9876543",
//!     "topic": "com.example.notes", "key_file": "AuthKey_XYZ9876543.p8" },
//!   { "team_id": "FGHIJ67890", "key_id": "KLM4567890",
//!     "topic": "com.example.tasks", "key_file": "AuthKey_KLM4567890.p8" }
//! ] }
//! ```
//!
//! The first app is the one a credential issued before relays served several
//! apps belongs to, so keep the app a relay served alone first. Every app is
//! for the relay's one APNs environment (`sandbox`).

mod error;

pub use error::Error;

use crate::attest::Verifier;
use p256::ecdsa::SigningKey;
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use sheprd_apns::{Config, Host, Sender, load_secret_key};
use std::{
    collections::HashMap,
    fmt, fs,
    io::{self, Read as _},
    path::Path,
};

/// The most apps one relay serves.
pub const MAX_APPS: usize = 32;
/// The key file an app that names none uses, as relays of one app read it.
const DEFAULT_KEY_FILE: &str = "AuthKey.p8";
/// The longest config read; a full list is a few kilobytes.
const MAX_FILE: u64 = 64 * 1024;
const ID_LEN: usize = 8;

/// An app, by the first bytes of the SHA-256 of `TEAM_ID.bundle.id`: App
/// Attest's RP ID hash. It names the app in a credential, so it stays the
/// same however the operator orders the list, and says nothing a phone does
/// not already know.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AppId([u8; ID_LEN]);

impl AppId {
    pub(crate) const LEN: usize = ID_LEN;

    /// The id of `app`, `TEAM_ID.bundle.id`.
    #[must_use]
    pub fn of(app: &str) -> Self {
        Self::from_rp_id_hash(&Sha256::digest(app).into())
    }

    /// The id of the app whose App Attest RP ID hash is `hash`.
    #[must_use]
    pub fn from_rp_id_hash(hash: &[u8; 32]) -> Self {
        let mut id = [0; ID_LEN];
        id.copy_from_slice(&hash[..ID_LEN]);
        Self(id)
    }

    pub(crate) fn bytes(&self) -> &[u8; ID_LEN] {
        &self.0
    }
}

impl From<[u8; ID_LEN]> for AppId {
    fn from(bytes: [u8; ID_LEN]) -> Self {
        Self(bytes)
    }
}

impl fmt::Display for AppId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

/// `TEAM_ID.bundle.id`, as App Attest names an app.
#[must_use]
pub fn name(config: &Config) -> String {
    format!("{}.{}", config.team_id, config.topic)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListFile {
    apps: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    key_file: Option<String>,
    key_id: String,
    #[serde(default)]
    sandbox: bool,
    team_id: String,
    topic: String,
}

/// The configured apps, in their order, all for one APNs environment.
#[derive(Debug)]
pub struct Apps {
    configs: Vec<Config>,
    environment: Host,
}

impl Apps {
    /// The apps in `secrets/apns/config.json`, in either shape, or `None`
    /// when there is no config. Blocking file I/O.
    pub fn load(secrets: &Path) -> crate::Result<Option<Self>> {
        let dir = sheprd_apns::dir(secrets);
        let path = dir.join("config.json");
        let bytes = match read_bounded(&path) {
            Ok(bytes) => bytes,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(Error::Read { path, source }.into()),
        };
        let list = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .filter(|value| value.get("apps").is_some());
        let Some(list) = list else {
            // One app, read exactly as before.
            return Ok(Config::load(secrets)?.map(Self::one));
        };
        let file: ListFile =
            serde_json::from_value(list).map_err(|source| Error::Format { path, source })?;
        Ok(Some(Self::from_entries(&dir, file.apps)?))
    }

    fn one(config: Config) -> Self {
        Self {
            environment: config.host,
            configs: vec![config],
        }
    }

    fn from_entries(dir: &Path, entries: Vec<Entry>) -> Result<Self, Error> {
        if !(1..=MAX_APPS).contains(&entries.len()) {
            return Err(Error::Count {
                count: entries.len(),
            });
        }
        let mut configs: Vec<Config> = Vec::with_capacity(entries.len());
        // Each key file's team and key id, as the first app to name it did.
        let mut keys: HashMap<String, (String, String)> = HashMap::new();
        for (index, entry) in entries.into_iter().enumerate() {
            let app = index + 1;
            let file = entry
                .key_file
                .unwrap_or_else(|| DEFAULT_KEY_FILE.to_owned());
            if !key_file_name(&file) {
                return Err(Error::KeyFile { app });
            }
            let owner = (entry.team_id.clone(), entry.key_id.clone());
            if keys.entry(file.clone()).or_insert_with(|| owner.clone()) != &owner {
                return Err(Error::SharedKey { app });
            }
            let key = load_secret_key(&dir.join(&file))
                .map(SigningKey::from)
                .map_err(|source| Error::App { app, source })?;
            let config = Config::from_parts(
                &entry.team_id,
                &entry.key_id,
                &entry.topic,
                entry.sandbox,
                key,
            )
            .map_err(|source| Error::App { app, source })?;
            if let Some(first) = configs.first()
                && first.host != config.host
            {
                return Err(Error::Environment { app });
            }
            let id = AppId::of(&name(&config));
            if configs
                .iter()
                .any(|earlier| AppId::of(&name(earlier)) == id)
            {
                return Err(Error::Duplicate { app });
            }
            configs.push(config);
        }
        let environment = configs.first().map_or(Host::Production, |first| first.host);
        Ok(Self {
            configs,
            environment,
        })
    }

    /// The APNs environment every app is for.
    #[must_use]
    pub fn environment(&self) -> Host {
        self.environment
    }

    /// Each app's credentials, in order.
    #[must_use]
    pub fn configs(&self) -> &[Config] {
        &self.configs
    }

    /// Checks attestations for these apps, against Apple's root.
    #[must_use]
    pub fn verifier(&self) -> Verifier {
        Verifier::apple_apps(self.configs.iter().map(name))
    }

    /// A sender for each app, with its own topic and key.
    pub fn into_senders(self) -> sheprd_apns::Result<Vec<Sender>> {
        self.configs.into_iter().map(Sender::new).collect()
    }
}

/// A `.p8` file in `apns/` itself: something before the extension and no
/// separator. `install-secrets.sh` copies `apns/*.p8`, so a key named
/// otherwise would pass `--check` here and be left behind on the droplet.
fn key_file_name(file: &str) -> bool {
    file.strip_suffix(".p8")
        .is_some_and(|stem| !stem.is_empty())
        && file
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'/' && byte != b'\\')
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(io::Error::from(io::ErrorKind::FileTooLarge));
    }
    Ok(bytes)
}
