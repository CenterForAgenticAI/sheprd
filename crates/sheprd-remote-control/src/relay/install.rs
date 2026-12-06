//! Install links: an iOS app shared with `sheprd phone share`, installed
//! over the air through a relay that serves them (`sheprd_relay::install`).
//!
//! A paired phone asks for a shared `.ipa`'s link
//! (`GET /api/v2/files/{key}/install`). Its secret is derived from this
//! computer's route key and the file, so the same file always has the same
//! link and nothing is stored. Asking opens the link for [`WINDOW`]: this
//! computer names the link's dial key on its relays, and a relay dialing
//! with it is answered with the file in the clear, as an 8-byte length and
//! the bytes, not the end-to-end tunnel. Past the window the key goes, and
//! the relay reaches nothing with the link.

pub(crate) mod ipa;

use super::Relays;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use sha2::Sha256;
use sheprd_relay::{Endpoint, RouteId, install::App, wire::Key};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::PoisonError,
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// How long a link stays open after the phone asks for it: room to tap
/// Install, and for iOS to retry.
pub(crate) const WINDOW: Duration = Duration::from_secs(60 * 60);
/// Links open at once; the oldest closes first.
const MAX_OPEN: usize = 4;
/// What the secret's derivation names, ahead of the file.
const INFO: &[u8] = b"sheprd-remote-control/install-link/v1\0";

/// The links open now, by their dial key: the shared file each serves,
/// and until when.
#[derive(Debug, Default)]
pub(super) struct Open(BTreeMap<Key, (String, Instant)>);

impl Open {
    fn prune(&mut self, now: Instant) {
        self.0.retain(|_, (_, until)| *until > now);
    }
}

pub(crate) use crate::control::InstallLink as Link;

/// Why a shared file has no install link.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("no shared file by that name, or it expired")]
    Gone,
    #[error("only an iOS app (.ipa) can be installed: {0}")]
    NotAnApp(String),
    #[error(
        "none of this computer's relays serves install links: turn them on (--install-links on) on a relay it listens on"
    )]
    NoRelay,
}

/// Opens the install link of the shared file `key`. Blocking: it reads the
/// app's `Info.plist`.
pub(crate) fn open(state_dir: &Path, relays: Option<&Relays>, key: &str) -> Result<Link, Refusal> {
    if !is_ipa(key) {
        return Err(Refusal::NotAnApp("its name does not end in .ipa".into()));
    }
    let path = crate::app::shared_files::resolve(state_dir, key).ok_or(Refusal::Gone)?;
    let meta = std::fs::metadata(&path).map_err(|_| Refusal::Gone)?;
    if !crate::app::shared_files::available(&meta) {
        return Err(Refusal::Gone);
    }
    let app = ipa::app(&path).map_err(|error| Refusal::NotAnApp(error.to_string()))?;
    relays
        .and_then(|relays| relays.install_link(key, &app, LISTEN_WAIT))
        .ok_or(Refusal::NoRelay)
}

/// How long opening a link waits for a relay to serve it: a computer no
/// phone reached lately stands by, and starts listening when the link opens.
const LISTEN_WAIT: Duration = Duration::from_secs(15);

/// Whether a shared file's name is an iOS app's.
pub(crate) fn is_ipa(key: &str) -> bool {
    key.len() > 4 && key[key.len() - 4..].eq_ignore_ascii_case(".ipa")
}

impl Relays {
    /// The link secret for the shared file `key`: HKDF-SHA256 of this
    /// computer's route key, so only it can make links to its own route.
    fn install_secret(&self, key: &str) -> [u8; 32] {
        let route_key = self.keys.route.to_bytes();
        let mut secret = [0; 32];
        // 32 bytes is far within what HKDF-SHA256 expands to.
        let _ = Hkdf::<Sha256>::new(None, &route_key)
            .expand_multi_info(&[INFO, key.as_bytes()], &mut secret);
        secret
    }

    /// Opens the link of the shared file `key` for [`WINDOW`], and names
    /// its dial key on every relay. Returns the route and the secret.
    pub(crate) fn open_install(&self, key: &str) -> (RouteId, [u8; 32]) {
        let secret = self.install_secret(key);
        let dial = sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(&secret));
        let now = Instant::now();
        {
            let mut open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
            open.prune(now);
            open.0.insert(dial, (key.to_owned(), now + WINDOW));
            while open.0.len() > MAX_OPEN {
                let oldest = open
                    .0
                    .iter()
                    .min_by_key(|(_, (_, until))| *until)
                    .map(|(key, _)| *key);
                if let Some(oldest) = oldest {
                    open.0.remove(&oldest);
                }
            }
        }
        self.devices_changed();
        (self.keys.route(), secret)
    }

    /// The dial keys of the links open now.
    pub(super) fn install_keys(&self) -> Vec<Key> {
        let mut open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
        open.prune(Instant::now());
        open.0.keys().copied().collect()
    }

    /// The shared file an open link with dial key `key` serves.
    pub(super) fn install_file(&self, key: &Key) -> Option<String> {
        let open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
        open.0
            .get(key)
            .filter(|(_, until)| *until > Instant::now())
            .map(|(file, _)| file.clone())
    }

    /// Records whether `endpoint`, now listened on, serves install links;
    /// `None` when it is no longer listened on.
    pub(super) fn set_install_links(&self, endpoint: &Endpoint, serves: Option<bool>) {
        let mut serving = self
            .install_relays
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = endpoint.to_string();
        if serves == Some(true) {
            serving.insert(key);
        } else {
            serving.remove(&key);
        }
    }

    /// The relay to give links on: of those listened on that serve them,
    /// the nearest.
    pub(crate) fn install_relay(&self) -> Option<Endpoint> {
        let serving = self
            .install_relays
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let rtt = self.rtt.lock().unwrap_or_else(PoisonError::into_inner);
        serving
            .iter()
            .min_by_key(|endpoint| rtt.get(*endpoint).copied().unwrap_or(Duration::MAX))
            .and_then(|endpoint| Endpoint::parse(endpoint).ok())
    }

    /// Opens the link of the shared file `key`, holding `app`, on the
    /// nearest relay that serves links, waiting up to `wait` for one: the
    /// open link is what makes relays that stood by listen. `None` when
    /// none serves them by then, and the link closes again.
    pub(crate) fn install_link(&self, key: &str, app: &App, wait: Duration) -> Option<Link> {
        let (route, secret) = self.open_install(key);
        let until = Instant::now() + wait;
        let relay = loop {
            if let Some(relay) = self.install_relay() {
                break relay;
            }
            if Instant::now() >= until {
                self.close_install(key);
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let secret = URL_SAFE_NO_PAD.encode(secret);
        let query = app.query();
        let manifest = relay.install_manifest(&route, &secret, &query);
        Some(Link {
            page: relay.install(&route, &secret, &query).to_string(),
            install: sheprd_relay::install::itms_services(manifest.as_str()),
            title: app.title.clone(),
            version: app.version.clone(),
        })
    }

    /// Closes the link of the shared file `key`, if open.
    fn close_install(&self, key: &str) {
        let closed = {
            let mut open = self.installs.lock().unwrap_or_else(PoisonError::into_inner);
            let before = open.0.len();
            open.0.retain(|_, (file, _)| file != key);
            open.0.len() != before
        };
        if closed {
            self.devices_changed();
        }
    }
}

/// Answers a relay's fetch for an open link: the shared file's length as
/// 8 bytes, big-endian, then its bytes; a length of zero when it is gone.
pub(super) async fn send(
    state_dir: &Path,
    file: &str,
    mut send: impl tokio::io::AsyncWrite + Unpin,
) -> std::io::Result<()> {
    let opened = match crate::app::shared_files::resolve(state_dir, file) {
        Some(path) => tokio::fs::File::open(path).await.ok(),
        None => None,
    };
    let Some(opened) = opened else {
        send.write_all(&0u64.to_be_bytes()).await?;
        return send.shutdown().await;
    };
    let meta = opened.metadata().await?;
    if !crate::app::shared_files::available(&meta) {
        send.write_all(&0u64.to_be_bytes()).await?;
        return send.shutdown().await;
    }
    send.write_all(&meta.len().to_be_bytes()).await?;
    let copied = tokio::io::copy(&mut opened.take(meta.len()), &mut send).await?;
    if copied != meta.len() {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    send.shutdown().await
}

#[cfg(test)]
mod tests;
