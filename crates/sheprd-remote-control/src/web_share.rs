//! The web share (`[remote] web_share`, `docs/web-share-plan.md`): this
//! computer's web app, the one phones use on the network, at a public
//! HTTPS address under its first relay's web zone,
//! `https://SHARE.HOST.ZONE/`, with a certificate a browser trusts and no
//! CA profile to install.
//!
//! The relay never holds the key. It answers DNS for its zone and routes
//! browsers by the TLS server name; this daemon gets a wildcard for
//! `*.HOST.ZONE` from Let's Encrypt by DNS-01 (`acme`), the relay
//! publishing the challenge value this computer's listener sets, and ends
//! each browser's TLS itself (`serve`). The share label is random and
//! kept (`store`), so an installed web app keeps its origin, and the
//! wildcard, not the label, is what Certificate Transparency logs.
//!
//! Only the first relay the daemon listens on serves the share: a second
//! would be another origin, and so another installed app.
//!
//! The same certificate serves webhooks (`[remote] webhooks`,
//! `docs/webhooks-plan.md`) at a second random label, `HOOKS.HOST.ZONE`,
//! whether or not the web app is on the web (`hooks`). A relay with no zone
//! may take them at its own name instead, which needs no certificate.

mod acme;
mod ct;
mod error;
pub(crate) mod hooks;
pub(crate) mod serve;
mod store;

pub use error::Error;
pub(crate) use error::Result;

use crate::control::WebShareState;
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use sheprd_relay::web_share::{AcmeValue, HostLabel, Zone};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use store::Store;
use tokio::sync::{mpsc, oneshot};

/// Let's Encrypt's production directory, the default CA.
pub(crate) const LETS_ENCRYPT: &str = "https://acme-v02.api.letsencrypt.org/directory";
/// The first wait after a failed attempt, doubling to [`LONGEST_RETRY`]:
/// Let's Encrypt allows few failed validations an hour.
const FIRST_RETRY: Duration = Duration::from_secs(15 * 60);
const LONGEST_RETRY: Duration = Duration::from_secs(6 * 60 * 60);
/// The least time between checks of a valid certificate.
const LEAST_CHECK: Duration = Duration::from_secs(60 * 60);

/// Where certificates come from: an ACME directory, and the root to trust
/// its HTTPS with when the system's roots do not, as for a private CA.
#[derive(Clone, Debug, Default)]
pub(crate) struct Directory {
    pub(crate) url: String,
    pub(crate) root: Option<PathBuf>,
}

impl Directory {
    /// Let's Encrypt, trusted through the system's roots.
    pub(crate) fn lets_encrypt() -> Self {
        Self {
            url: LETS_ENCRYPT.to_owned(),
            root: None,
        }
    }
}

/// A request to the relay listener to set or clear the DNS-01 value, and
/// where its answer goes.
pub(crate) type AcmeCall = (
    Option<AcmeValue>,
    oneshot::Sender<std::result::Result<(), sheprd_relay::client::Error>>,
);

/// A certificate ready to serve: its TLS configuration, the names it
/// covers, its normalized hex serial number, and when it is valid.
#[derive(Clone)]
pub(crate) struct TlsCertificate {
    pub(crate) config: Arc<ServerConfig>,
    pub(crate) names: Vec<String>,
    pub(crate) serial: String,
    pub(crate) not_before: SystemTime,
    pub(crate) not_after: SystemTime,
}

impl std::fmt::Debug for TlsCertificate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TlsCertificate")
            .field("names", &self.names)
            .field("not_after", &self.not_after)
            .finish_non_exhaustive()
    }
}

impl TlsCertificate {
    /// A chain and its key, both PEM, as the CA and `store` give them.
    pub(crate) fn from_pem(chain: &str, key: &str) -> Result<Self> {
        let certificates: Vec<CertificateDer<'static>> =
            CertificateDer::pem_slice_iter(chain.as_bytes())
                .collect::<std::result::Result<_, _>>()
                .map_err(|_| Error::Certificate)?;
        let leaf = certificates.first().ok_or(Error::Certificate)?;
        let (_, parsed) =
            x509_parser::parse_x509_certificate(leaf).map_err(|_| Error::Certificate)?;
        let names = parsed
            .subject_alternative_name()
            .ok()
            .flatten()
            .map(|extension| {
                extension
                    .value
                    .general_names
                    .iter()
                    .filter_map(|name| match name {
                        x509_parser::extensions::GeneralName::DNSName(name) => {
                            Some(name.to_ascii_lowercase())
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let time = |seconds: i64| {
            u64::try_from(seconds)
                .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap_or(UNIX_EPOCH)
        };
        let serial = ct::normalize_serial_bytes(parsed.raw_serial());
        let not_before = time(parsed.validity().not_before.timestamp());
        let not_after = time(parsed.validity().not_after.timestamp());
        let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|_| Error::Certificate)?;
        let mut config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(Error::Tls)?
                .with_no_client_auth()
                .with_single_cert(certificates, key)
                .map_err(Error::Tls)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self {
            config: Arc::new(config),
            names,
            serial,
            not_before,
            not_after,
        })
    }

    /// Whether it is valid at `now`.
    fn valid_at(&self, now: SystemTime) -> bool {
        self.not_before <= now && now < self.not_after
    }

    /// Whether it covers `name` and is valid at `now`.
    fn covers(&self, name: &str, now: SystemTime) -> bool {
        self.names.iter().any(|covered| covered == name) && self.valid_at(now)
    }

    /// When to renew: with a third of its life left.
    fn renew_at(&self) -> SystemTime {
        let life = self
            .not_after
            .duration_since(self.not_before)
            .unwrap_or_default();
        self.not_after
            .checked_sub(life / 3)
            .unwrap_or(self.not_before)
    }
}

/// What browsers are served now: the certificate and the share's names.
#[derive(Clone, Debug)]
struct Current {
    certificate: TlsCertificate,
    /// `SHARE.HOST.ZONE`, lowercase.
    name: String,
    /// `HOOKS.HOST.ZONE`, lowercase, when webhooks are on.
    hooks_name: Option<String>,
}

/// What the share's names serve: the web app, webhooks, or both.
#[derive(Clone, Debug, Default)]
pub(crate) struct Serves {
    /// The web app at the share label (`[remote] web_share`).
    pub(crate) ui: bool,
    /// Webhooks at the hooks label (`[remote] webhooks`), handed to the
    /// automation daemon at this socket.
    pub(crate) hooks: Option<PathBuf>,
}

/// What a name under the host reached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Ui,
    Hooks,
}

/// What the share serves and says now, and which listener owns it, under
/// one lock: a listener that ended can then never clear what a newer one
/// installed, however their steps interleave.
#[derive(Debug)]
struct Active {
    /// Bumped each time a listener takes the share ([`WebShare::begin`]).
    generation: u64,
    current: Option<Current>,
    status: WebShareState,
    /// Active Certificate Transparency warning for this generation, if any.
    ct_warning: Option<String>,
    /// Where webhooks are sent, once a relay with a zone named the host.
    hooks_url: Option<String>,
    /// Where they are sent instead on a relay that takes them at its own
    /// name, whatever the certificate's state.
    relayed: Option<hooks::Address>,
    /// That relay has no dial key left for them.
    relay_full: bool,
}

/// This computer's web share.
#[derive(Debug)]
pub(crate) struct WebShare {
    active: RwLock<Active>,
    /// Where certificates come from.
    directory: Directory,
    /// Certificate Transparency query endpoint, enabled for Let's Encrypt
    /// production so unexpected certificates for this host get surfaced.
    ct_url: Option<String>,
    label: String,
    /// The hooks label, when webhooks are on.
    hooks_label: Option<String>,
    /// What this computer's addresses on relays come from, when webhooks are
    /// on.
    hooks_secret: Option<[u8; 32]>,
    serves: Serves,
    /// Deliveries in the current minute, for every hook together.
    hooks_window: std::sync::Mutex<hooks::Window>,
    store: Store,
}

impl WebShare {
    /// Loads the kept share label, making one if there is none, from
    /// `state_dir`, getting certificates from `directory`, to serve the
    /// web app alone. Blocking.
    #[cfg(test)]
    pub(crate) fn load(state_dir: &Path, directory: Directory) -> Result<Self> {
        Self::serving(
            state_dir,
            directory,
            Serves {
                ui: true,
                hooks: None,
            },
        )
    }

    /// As [`Self::load`], serving what `serves` names, and loading or
    /// making the hooks label when webhooks are on. Blocking.
    pub(crate) fn serving(state_dir: &Path, directory: Directory, serves: Serves) -> Result<Self> {
        let store = Store::new(state_dir);
        let hooks_label = serves
            .hooks
            .is_some()
            .then(|| store.hooks_label())
            .transpose()?;
        let hooks_secret = serves
            .hooks
            .is_some()
            .then(|| store.hooks_secret())
            .transpose()?;
        let ct_url = (directory.url == LETS_ENCRYPT).then(|| ct::DEFAULT_URL.to_owned());
        Ok(Self {
            active: RwLock::new(Active {
                generation: 0,
                current: None,
                status: WebShareState::Waiting,
                ct_warning: None,
                hooks_url: None,
                relayed: None,
                relay_full: false,
            }),
            directory,
            ct_url,
            label: store.label()?,
            hooks_label,
            hooks_secret,
            serves,
            hooks_window: std::sync::Mutex::new(hooks::Window::default()),
            store,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_ct_url(mut self, url: Option<String>) -> Self {
        self.ct_url = url;
        self
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Active> {
        self.active.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Active> {
        self.active.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The share's TLS configuration, once it has a certificate.
    pub(crate) fn tls(&self) -> Option<Arc<ServerConfig>> {
        self.read()
            .current
            .as_ref()
            .map(|current| Arc::clone(&current.certificate.config))
    }

    /// What a client that asked for `asked` reached: the share's own name
    /// or the hooks name, each only while it is on, and nothing for another
    /// name under the same wildcard.
    pub(crate) fn target(&self, asked: Option<&str>) -> Option<Target> {
        let active = self.read();
        let (current, asked) = (active.current.as_ref()?, asked?);
        if self.serves.ui && current.name.eq_ignore_ascii_case(asked) {
            return Some(Target::Ui);
        }
        current
            .hooks_name
            .as_deref()
            .filter(|name| name.eq_ignore_ascii_case(asked))
            .map(|_| Target::Hooks)
    }

    /// The share's origin, as browsers send it, while it serves the web app.
    pub(crate) fn origin(&self) -> Option<String> {
        self.read()
            .current
            .as_ref()
            .filter(|_| self.serves.ui)
            .map(|current| format!("https://{}", current.name))
    }

    /// Where the share and its certificate stand.
    pub(crate) fn status(&self) -> WebShareState {
        self.read().status.clone()
    }

    /// Where the web app's share stands, for `sheprd remote status`; none
    /// when only webhooks are on.
    pub(crate) fn ui_status(&self) -> Option<WebShareState> {
        self.serves.ui.then(|| self.status())
    }

    /// Where webhooks stand, for `sheprd remote status`: the certificate's
    /// state, with the URL deliveries are sent under; none when they are off.
    pub(crate) fn hooks_status(&self) -> Option<WebShareState> {
        self.serves.hooks.as_ref()?;
        let active = self.read();
        if active.relayed.is_some() && active.relay_full {
            return Some(WebShareState::Failed {
                url: None,
                error: format!(
                    "the relay takes at most {} paired devices and computers here, which leaves \
                     no room for webhooks; remove one",
                    sheprd_relay::wire::MAX_DIAL_KEYS
                ),
            });
        }
        if let Some(address) = &active.relayed {
            return Some(WebShareState::Relayed {
                url: address.url.clone(),
            });
        }
        let url = active.hooks_url.clone();
        Some(match active.status.clone() {
            WebShareState::Issuing { .. } => match url {
                Some(url) => WebShareState::Issuing { url },
                None => WebShareState::Waiting,
            },
            WebShareState::Ready {
                expires, warning, ..
            } => match url {
                Some(url) => WebShareState::Ready {
                    url,
                    expires,
                    warning,
                },
                None => WebShareState::Waiting,
            },
            WebShareState::Failed { error, .. } => WebShareState::Failed { url, error },
            other => other,
        })
    }

    /// Takes webhooks at `address`, on the relay of the listener that began
    /// `generation`, until it stops.
    pub(crate) fn relay_hooks(&self, generation: u64, address: hooks::Address) {
        let mut active = self.write();
        if active.generation == generation {
            active.relayed = Some(address);
        }
    }

    /// Whether the relay of the listener that began `generation` has a dial
    /// key left for webhooks.
    pub(crate) fn hooks_fit(&self, generation: u64, fit: bool) {
        let mut active = self.write();
        if active.generation == generation {
            active.relay_full = !fit;
        }
    }

    /// Whether webhooks are on.
    pub(crate) fn takes_hooks(&self) -> bool {
        self.serves.hooks.is_some()
    }

    /// This computer's webhooks address on `endpoint`, where it listens on
    /// `route`, when webhooks are on.
    pub(crate) fn hooks_address(
        &self,
        endpoint: &sheprd_relay::Endpoint,
        route: &sheprd_relay::RouteId,
    ) -> Option<hooks::Address> {
        self.hooks_secret
            .as_ref()
            .map(|secret| hooks::Address::new(secret, endpoint, route))
    }

    /// Whether a dial with `key` is a relay handing over a webhook.
    pub(crate) fn takes_hooks_from(&self, key: &sheprd_relay::wire::Key) -> bool {
        self.read()
            .relayed
            .as_ref()
            .is_some_and(|address| address.key == *key)
    }

    /// The automation daemon's socket for webhooks, when they are on.
    fn hooks_socket(&self) -> Option<&Path> {
        self.serves.hooks.as_deref()
    }

    /// The hooks name under `zone` for `host`, when webhooks are on.
    fn hooks_name(&self, zone: &Zone, host: &HostLabel) -> Option<String> {
        self.hooks_label
            .as_deref()
            .map(|label| zone.share_name(label, host))
    }

    /// A listener takes the share, which serves nothing until it installs
    /// a certificate and says `status` meanwhile. Returns its generation,
    /// which every later step of that listener names.
    pub(crate) fn begin(&self, status: WebShareState) -> u64 {
        let mut active = self.write();
        active.generation = active.generation.wrapping_add(1);
        active.current = None;
        active.ct_warning = None;
        active.hooks_url = None;
        active.relayed = None;
        active.relay_full = false;
        active.status = status;
        active.generation
    }

    /// Clears any certificate that no longer serves and says `status`, if
    /// `generation` still owns the share.
    fn clear_with_status(&self, generation: u64, status: WebShareState) {
        let mut active = self.write();
        if active.generation == generation {
            active.current = None;
            active.status = status;
        }
    }

    /// Records a failed issuance for `generation`: clears any expired
    /// certificate and sets `Failed` unless a still-valid certificate keeps
    /// serving.
    fn record_issue_failure(&self, generation: u64, url: String, error: String, now: SystemTime) {
        let mut active = self.write();
        if active.generation != generation {
            return;
        }
        if active
            .current
            .as_ref()
            .is_some_and(|current| !current.certificate.valid_at(now))
        {
            active.current = None;
        }
        if active.current.is_none() {
            active.status = WebShareState::Failed {
                url: Some(url),
                error,
            };
        }
    }

    fn install(
        &self,
        generation: u64,
        certificate: TlsCertificate,
        name: String,
        hooks_name: Option<String>,
    ) {
        let url = format!("https://{name}/");
        let expires = certificate
            .not_after
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let mut active = self.write();
        if active.generation != generation {
            return;
        }
        let warning = active.ct_warning.clone();
        active.current = Some(Current {
            certificate,
            name,
            hooks_name,
        });
        active.status = WebShareState::Ready {
            url,
            expires,
            warning,
        };
    }

    fn set_ct_warning(&self, generation: u64, warning: Option<String>) {
        let mut active = self.write();
        if active.generation != generation {
            return;
        }
        active.ct_warning = warning.clone();
        if let WebShareState::Ready { warning: slot, .. } = &mut active.status {
            *slot = warning;
        }
    }

    /// The listener that began `generation` stopped: browsers can no longer
    /// reach the share, so it serves nothing and waits for a relay again,
    /// unless a newer listener took over meanwhile.
    pub(crate) fn stop(&self, generation: u64) {
        let mut active = self.write();
        if active.generation != generation {
            return;
        }
        active.current = None;
        active.ct_warning = None;
        active.hooks_url = None;
        active.relayed = None;
        active.relay_full = false;
        active.status = WebShareState::Waiting;
    }

    fn set_hooks_url(&self, generation: u64, url: Option<String>) {
        let mut active = self.write();
        if active.generation == generation {
            active.hooks_url = url;
        }
    }

    /// The share's name under `zone` for `host`.
    pub(crate) fn name(&self, zone: &Zone, host: &HostLabel) -> String {
        zone.share_name(&self.label, host)
    }

    /// Keeps a valid certificate for `host` under `zone`, getting one when
    /// there is none and renewing it with a third of its life left, for as
    /// long as the listener that answers `acme` lives. Aborted with it.
    pub(crate) async fn maintain(
        self: Arc<Self>,
        generation: u64,
        zone: Zone,
        host: HostLabel,
        acme: mpsc::Sender<AcmeCall>,
    ) {
        let wildcard = zone.wildcard(&host);
        let name = self.name(&zone, &host);
        let hooks_name = self.hooks_name(&zone, &host);
        self.set_hooks_url(
            generation,
            hooks_name
                .as_ref()
                .map(|name| format!("https://{name}{}", crate::hooks::PATH_PREFIX)),
        );
        let url = format!("https://{name}/");
        let mut retry = FIRST_RETRY;
        loop {
            let kept = {
                let store = self.store.clone();
                let directory = self.directory.url.clone();
                tokio::task::spawn_blocking(move || store.certificate(&directory))
                    .await
                    .ok()
                    .flatten()
            };
            let now = SystemTime::now();
            if let Some(certificate) = kept.filter(|kept| kept.covers(&wildcard, now)) {
                let serial = certificate.serial.clone();
                let store = self.store.clone();
                let _ = tokio::task::spawn_blocking(move || store.record_serial(&serial)).await;
                let renew_at = certificate.renew_at();
                if now < renew_at {
                    self.install(generation, certificate, name.clone(), hooks_name.clone());
                    retry = FIRST_RETRY;
                    self.check_ct(generation, &zone, &host).await;
                    let mut remaining = renew_at
                        .duration_since(now)
                        .unwrap_or_default()
                        .max(LEAST_CHECK);
                    while !remaining.is_zero() {
                        let nap = remaining.min(ct::CHECK_INTERVAL);
                        tokio::time::sleep(nap).await;
                        remaining = remaining.saturating_sub(nap);
                        if !remaining.is_zero() {
                            self.check_ct(generation, &zone, &host).await;
                        }
                    }
                    continue;
                }
                // Due for renewal: keep serving it while a new one comes.
                self.install(generation, certificate, name.clone(), hooks_name.clone());
            } else {
                self.clear_with_status(generation, WebShareState::Issuing { url: url.clone() });
            }
            // Check CT before issuing so a certificate minted behind our back
            // is noticed even if issuance has not completed, without racing
            // our own in-flight precertificate.
            self.check_ct(generation, &zone, &host).await;
            match self.issue(&wildcard, &acme).await {
                Ok(()) => continue,
                Err(error) => {
                    let error = chain(&error);
                    tracing::warn!(%error, "the web share's certificate could not be issued");
                    self.record_issue_failure(generation, url.clone(), error, SystemTime::now());
                    tokio::time::sleep(retry).await;
                    retry = (retry * 2).min(LONGEST_RETRY);
                }
            }
        }
    }

    /// Queries Certificate Transparency for certificates under `host.zone`
    /// that this computer did not request, logging and surfacing a warning.
    async fn check_ct(&self, generation: u64, zone: &Zone, host: &HostLabel) {
        let Some(base_url) = self.ct_url.clone() else {
            return;
        };
        let host_domain = format!("{host}.{zone}");
        let active_serial = self
            .read()
            .current
            .as_ref()
            .map(|current| current.certificate.serial.clone());
        let store = self.store.clone();
        let host_for_query = host_domain.clone();
        let result = tokio::task::spawn_blocking(move || {
            let mut known = store.known_serials();
            if let Some(serial) = active_serial {
                known.insert(serial);
            }
            ct::fetch_unexpected(&base_url, &host_for_query, &known, SystemTime::now())
        })
        .await;
        match result {
            Ok(Ok(unexpected)) => {
                let warning = ct::format_warning(&host_domain, &unexpected);
                if let Some(ref message) = warning {
                    tracing::warn!(
                        host = %host_domain,
                        count = unexpected.len(),
                        warning = %message,
                        "unexpected certificate in Certificate Transparency for web share host"
                    );
                }
                self.set_ct_warning(generation, warning);
            }
            Ok(Err(error)) => {
                tracing::debug!(
                    host = %host_domain,
                    %error,
                    "Certificate Transparency check failed; keeping prior status"
                );
            }
            Err(_) => {}
        }
    }

    /// Gets a certificate for `wildcard` and keeps it.
    async fn issue(&self, wildcard: &str, acme: &mpsc::Sender<AcmeCall>) -> Result<()> {
        let credentials = {
            let store = self.store.clone();
            let directory = self.directory.url.clone();
            tokio::task::spawn_blocking(move || store.account(&directory))
                .await
                .ok()
                .flatten()
        };
        let store = self.store.clone();
        let set_txt = |value: Option<AcmeValue>| {
            let acme = acme.clone();
            async move {
                let (reply, answer) = oneshot::channel();
                acme.send((value, reply))
                    .await
                    .map_err(|_| Error::Stopped)?;
                answer.await.map_err(|_| Error::Stopped)??;
                Ok(())
            }
        };
        let issued = acme::issue(
            &self.directory,
            credentials,
            |credentials| store.keep_account(&self.directory.url, credentials),
            wildcard,
            set_txt,
        )
        .await?;
        // Checked before it is kept: a chain that does not parse must not
        // replace a working one.
        let parsed = TlsCertificate::from_pem(&issued.chain, &issued.key)?;
        let serial = parsed.serial;
        let store = self.store.clone();
        let directory = self.directory.url.clone();
        tokio::task::spawn_blocking(move || {
            store.record_serial(&serial)?;
            store.keep_certificate(&directory, &issued.chain, &issued.key)
        })
        .await
        .map_err(|_| Error::Stopped)??;
        Ok(())
    }
}

/// `error` and each of its causes, as `sheprd remote status` shows them.
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// Where this computer's webhooks stand; `None` while they are off.
pub(crate) fn hooks_status(state: &crate::web::State) -> Option<WebShareState> {
    state.relay.as_ref()?.web_share()?.hooks_status()
}

#[cfg(test)]
mod tests;
