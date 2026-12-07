//! Firebase Cloud Messaging (FCM) HTTP v1 sender and Android secrets loading.
//!
//! Layout inside the relay's `--secrets DIR`:
//! - `fcm/config.json`: either one app, with its service account in
//!   `fcm/service-account.json`:
//!   `{ "package_name": "org.sheprd.remote", "signature_digests": ["<64 hex>"], "sandbox": false, "allow_software_attestation": false }`
//!   or a list of up to [`crate::apps::MAX_APPS`] apps, each optionally naming
//!   its `service_account_file` (a `.json` file in `fcm/`, default
//!   `service-account.json`) so apps in one Firebase project can share a
//!   service account and apps in separate projects can use their own:
//!   `{ "apps": [ { "package_name": "org.sheprd.remote", "signature_digests": ["<64 hex>"], "service_account_file": "service-account.json" }, ... ] }`
//! - `fcm/service-account.json` (and any other `.json` service accounts named):
//!   Google Cloud / Firebase service account JSON with `project_id`,
//!   `client_email`, `private_key` (PKCS#8 RSA PEM), optional `token_uri`.
//! - `fcm/attestation-roots.pem`: PEM-encoded trusted Android hardware
//!   attestation root CA certificate(s).
//!
//! The first app is the one a credential issued before relays served several
//! Android apps belongs to, so keep the app a relay served alone first. Every
//! app is for the relay's one environment (`sandbox`). Every secret file is
//! checked with `sheprd_apns::is_private` before reading.

mod oauth;
mod send;

pub use oauth::ServiceAccount;
pub use send::{FcmSender, build_message, outcome};

use crate::{
    apps::{AppId, MAX_APPS},
    attest::{AndroidApp, AndroidVerifier},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use sheprd_apns::{Host, is_private};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
};
use x509_parser::{certificate::X509Certificate, prelude::FromDer as _};

const CONFIG_FILE: &str = "config.json";
const DEFAULT_SERVICE_ACCOUNT_FILE: &str = "service-account.json";
/// The longest config read; a full list is a few kilobytes.
const MAX_CONFIG_FILE: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("FCM attestation roots in {} contain no valid certificates", path.display())]
    AttestationRoots { path: PathBuf },
    #[error("could not read the FCM response body")]
    Body(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("invalid FCM config in {}", path.display())]
    Config { path: PathBuf },
    #[error("could not reach FCM or Google OAuth")]
    Connect(#[source] io::Error),
    #[error("the FCM config lists {count} apps, and a relay serves 1 to {MAX_APPS}")]
    Count { count: usize },
    #[error("app {app} in the FCM config repeats an earlier app's package_name")]
    Duplicate { app: usize },
    #[error("app {app} in the FCM config is for another environment than the first")]
    Environment { app: usize },
    #[error("invalid host {host}")]
    Host { host: String },
    #[error("could not build or exchange an FCM HTTP request")]
    Http(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("could not parse or build FCM JSON")]
    Json(#[from] serde_json::Error),
    #[error("{} is open to other users", path.display())]
    NotPrivate { path: PathBuf },
    #[error("could not obtain an FCM OAuth2 access token (status {status})")]
    OAuth { status: u16 },
    #[error("could not sign an FCM OAuth2 JWT with the service account key")]
    PrivateKey,
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("app {app} in the FCM config must name a .json service_account_file in fcm/")]
    ServiceAccountFile { app: usize },
    #[error("FCM request timed out")]
    Timeout,
    #[error("could not configure TLS for FCM")]
    Tls(#[source] rustls::Error),
    // keep-sorted end
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawList {
    apps: Vec<RawApp>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApp {
    #[serde(default)]
    allow_software_attestation: bool,
    package_name: String,
    #[serde(default)]
    sandbox: bool,
    #[serde(default)]
    service_account_file: Option<String>,
    #[serde(default)]
    signature_digests: Vec<String>,
}

/// One checked Android app loaded from `--secrets DIR/fcm/`.
pub struct FcmAppConfig {
    pub allow_software_attestation: bool,
    pub package_name: String,
    pub service_account: ServiceAccount,
    pub signature_digests: Vec<[u8; 32]>,
}

impl FcmAppConfig {
    /// The app's id: the first bytes of the SHA-256 of its package name.
    #[must_use]
    pub fn app_id(&self) -> AppId {
        AppId::of(&self.package_name)
    }
}

/// Checked FCM & Android attestation configuration loaded from `--secrets DIR/fcm/`.
pub struct FcmConfig {
    pub apps: Vec<FcmAppConfig>,
    pub attestation_roots: Vec<Vec<u8>>,
    pub host: Host,
}

impl FcmConfig {
    /// Loads `DIR/fcm/` when `DIR/fcm/config.json` exists, or returns `Ok(None)`
    /// when Android/FCM is not configured on this relay.
    pub fn load(secrets_dir: &Path) -> Result<Option<Self>> {
        let dir = secrets_dir.join("fcm");
        let config_path = dir.join(CONFIG_FILE);
        if !config_path.exists() {
            return Ok(None);
        }
        let raw_bytes = read_private_bounded(&config_path, MAX_CONFIG_FILE)?;
        let value: serde_json::Value = serde_json::from_slice(&raw_bytes)?;
        let raw_apps: Vec<RawApp> = if value.get("apps").is_some() {
            let list: RawList = serde_json::from_value(value)?;
            list.apps
        } else {
            vec![serde_json::from_value(value)?]
        };

        if !(1..=MAX_APPS).contains(&raw_apps.len()) {
            return Err(Error::Count {
                count: raw_apps.len(),
            });
        }

        let mut apps: Vec<FcmAppConfig> = Vec::with_capacity(raw_apps.len());
        let mut accounts: HashMap<String, ServiceAccount> = HashMap::new();
        let mut expected_sandbox: Option<bool> = None;

        for (index, raw) in raw_apps.into_iter().enumerate() {
            let app = index + 1;
            if raw.package_name.trim().is_empty()
                || !raw
                    .package_name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
            {
                return Err(Error::Config { path: config_path });
            }
            if raw.signature_digests.is_empty() {
                return Err(Error::Config { path: config_path });
            }
            let mut signature_digests = Vec::with_capacity(raw.signature_digests.len());
            for hex in &raw.signature_digests {
                signature_digests.push(parse_sha256_hex(hex).ok_or_else(|| Error::Config {
                    path: config_path.clone(),
                })?);
            }
            if let Some(first_sandbox) = expected_sandbox {
                if raw.sandbox != first_sandbox {
                    return Err(Error::Environment { app });
                }
            } else {
                expected_sandbox = Some(raw.sandbox);
            }
            let id = AppId::of(&raw.package_name);
            if apps.iter().any(|earlier| earlier.app_id() == id) {
                return Err(Error::Duplicate { app });
            }
            let sa_file = raw
                .service_account_file
                .unwrap_or_else(|| DEFAULT_SERVICE_ACCOUNT_FILE.to_owned());
            if !service_account_file_name(&sa_file) {
                return Err(Error::ServiceAccountFile { app });
            }
            let service_account = match accounts.get(&sa_file) {
                Some(cached) => cached.clone(),
                None => {
                    let sa_path = dir.join(&sa_file);
                    let sa_bytes = read_private(&sa_path)?;
                    let parsed = ServiceAccount::from_json(&sa_bytes)?;
                    accounts.insert(sa_file, parsed.clone());
                    parsed
                }
            };
            apps.push(FcmAppConfig {
                allow_software_attestation: raw.allow_software_attestation,
                package_name: raw.package_name,
                service_account,
                signature_digests,
            });
        }

        let roots_path = dir.join("attestation-roots.pem");
        let roots_bytes = read_private(&roots_path)?;
        let attestation_roots =
            parse_pem_certificates(&roots_bytes).ok_or_else(|| Error::AttestationRoots {
                path: roots_path.clone(),
            })?;
        if attestation_roots.is_empty() {
            return Err(Error::AttestationRoots { path: roots_path });
        }
        for der in &attestation_roots {
            if X509Certificate::from_der(der).is_err() {
                return Err(Error::AttestationRoots { path: roots_path });
            }
        }

        Ok(Some(Self {
            apps,
            attestation_roots,
            host: if expected_sandbox.unwrap_or(false) {
                Host::Sandbox
            } else {
                Host::Production
            },
        }))
    }

    #[must_use]
    pub fn verifier(&self) -> AndroidVerifier {
        let apps = self
            .apps
            .iter()
            .map(|app| AndroidApp {
                allow_software: app.allow_software_attestation,
                package_name: app.package_name.clone(),
                signature_digests: app.signature_digests.clone(),
            })
            .collect();
        AndroidVerifier::with_apps(apps, self.attestation_roots.clone())
    }

    /// One sender per configured Android app, each with its own service account.
    pub fn into_senders(self) -> Result<Vec<(AppId, FcmSender)>> {
        self.apps
            .into_iter()
            .map(|app| {
                let id = app.app_id();
                Ok((id, FcmSender::new(app.service_account)?))
            })
            .collect()
    }
}

/// A non-hidden `.json` file in `fcm/` other than `config.json`: something
/// before the extension, no leading dot, and no path separator.
/// `install-secrets.sh` copies `fcm/*.json`, which skips dotfiles, so a file
/// named otherwise would pass `--check` here and be left behind on the droplet.
fn service_account_file_name(file: &str) -> bool {
    file != CONFIG_FILE
        && !file.starts_with('.')
        && file
            .strip_suffix(".json")
            .is_some_and(|stem| !stem.is_empty())
        && file
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'/' && byte != b'\\')
}

fn read_private(path: &Path) -> Result<Vec<u8>> {
    let read = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    if !is_private(&fs::symlink_metadata(path).map_err(read)?) {
        return Err(Error::NotPrivate {
            path: path.to_owned(),
        });
    }
    fs::read(path).map_err(read)
}

fn read_private_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let read = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    if !is_private(&fs::symlink_metadata(path).map_err(read)?) {
        return Err(Error::NotPrivate {
            path: path.to_owned(),
        });
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(read)?
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(read)?;
    if bytes.len() as u64 > max_bytes {
        return Err(read(io::Error::from(io::ErrorKind::FileTooLarge)));
    }
    Ok(bytes)
}

fn parse_sha256_hex(text: &str) -> Option<[u8; 32]> {
    let cleaned: String = text.trim().chars().filter(|&c| c != ':').collect();
    if cleaned.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let pair = cleaned.get(i * 2..i * 2 + 2)?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}

/// Parses one or more `-----BEGIN CERTIFICATE-----` PEM blocks into DER bytes.
pub(crate) fn parse_pem_certificates(pem: &[u8]) -> Option<Vec<Vec<u8>>> {
    let text = std::str::from_utf8(pem).ok()?;
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line == "-----BEGIN CERTIFICATE-----" {
            current = Some(String::new());
        } else if line == "-----END CERTIFICATE-----" {
            let b64 = current.take()?;
            let der = STANDARD.decode(b64).ok()?;
            out.push(der);
        } else if let Some(buf) = current.as_mut() {
            buf.push_str(line);
        }
    }
    if current.is_some() {
        return None;
    }
    Some(out)
}
