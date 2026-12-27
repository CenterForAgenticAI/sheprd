//! Starting the relay: its secrets, its store, and its socket.

use crate::{
    Backend, Error, Options, Result,
    apps::{self, Apps},
    attest::{AndroidVerifier, Verifier},
    credential::Issuer,
    dashboard::{self, Operator},
    fcm::FcmConfig,
    handle::Keyring,
    limit::Rates,
    relay::{DualGateway, Relay},
    store::{Memory, Sqlite, Store},
    web::{self, Source},
};
#[cfg(feature = "postgres")]
use secrecy::SecretString;
use secrecy::{ExposeSecret, SecretSlice};
use sheprd_apns::{Host, is_private, load_secret_key};
use sheprd_relay::ops::{Scrapes, Secret, auth::Account};
use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::net::TcpListener;

/// How often expired revocations are dropped.
const PURGE: Duration = Duration::from_secs(60 * 60);
const MIN_SECRET: usize = 32;
/// How often the metrics token's file is read again.
const TOKEN_EVERY: Duration = Duration::from_secs(30);
/// The shortest metrics token taken, as long as the dashboard's.
const MIN_TOKEN: usize = 24;

/// Runs the relay until it is told to stop, or with `--check`, loads its
/// secrets and stops without opening a store or a socket.
pub async fn serve(options: Options) -> Result<()> {
    if options.check {
        let secrets = Secrets::load(&options.secrets)?;
        for app in &secrets.apps {
            tracing::info!(
                platform = "apns",
                app,
                host = secrets.environment.name(),
                "would push for"
            );
        }
        let environment = match secrets.environment {
            Host::Production => "production",
            Host::Sandbox => "sandbox",
        };
        for (app, project) in &secrets.fcm_apps {
            tracing::info!(
                platform = "fcm",
                app,
                project,
                environment,
                host = "fcm.googleapis.com",
                "would push for"
            );
        }
        return Ok(());
    }
    match &options.backend {
        Backend::Memory => run(&options, Memory::default()).await,
        Backend::Postgres => postgres(&options).await,
        Backend::Sqlite(path) => run(&options, Sqlite::open(path)?).await,
    }
}

#[cfg(feature = "postgres")]
async fn postgres(options: &Options) -> Result<()> {
    use crate::store::Postgres;
    let path = options.secrets.join("postgres-url");
    let bytes = read_private(&path)?;
    let url = std::str::from_utf8(bytes.expose_secret())
        .map(|url| SecretString::from(url.trim()))
        .map_err(|_| Error::SecretSize { path: path.clone() })?;
    let ca = options.secrets.join("postgres-ca.pem");
    let ca = ca.exists().then_some(ca.as_path());
    run(options, Postgres::connect(&url, ca).await?).await
}

#[cfg(not(feature = "postgres"))]
async fn postgres(_: &Options) -> Result<()> {
    Err(Error::NoPostgres)
}

/// Everything the relay reads from its secrets directory, each checked as
/// the relay uses it. Supports APNs only, FCM only, or both together.
pub(crate) struct Secrets {
    android: Option<AndroidVerifier>,
    /// Each APNs app, as `TEAM_ID.bundle.id`, in order.
    pub(crate) apps: Vec<String>,
    attestations: Option<Verifier>,
    /// The dashboard's token, when the operator set one.
    dashboard: Option<Account>,
    environment: Host,
    /// Each FCM app, as `(package_name, project_id)`, in order.
    pub(crate) fcm_apps: Vec<(String, String)>,
    gateway: DualGateway,
    issuer: Issuer,
    keys: Keyring,
    /// The token `/metrics` takes: its own, or without one the dashboard's.
    metrics: Option<Secret>,
    platforms: &'static str,
}

impl Secrets {
    pub(crate) fn load(dir: &Path) -> Result<Self> {
        let apns_config = Apps::load(dir)?;
        let fcm_config = FcmConfig::load(dir)?;
        let (environment, platforms) = match (&apns_config, &fcm_config) {
            (Some(apns), Some(fcm)) => {
                if apns.environment() != fcm.host {
                    return Err(Error::EnvironmentMismatch);
                }
                (apns.environment(), "apns+fcm")
            }
            (Some(apns), None) => (apns.environment(), "apns"),
            (None, Some(fcm)) => (fcm.host, "fcm"),
            (None, None) => {
                return Err(Error::NoApnsConfig {
                    path: dir.to_owned(),
                });
            }
        };
        // The apps App Attest names: each APNs topic is its app's bundle id.
        let attestations = apns_config.as_ref().map(Apps::verifier);
        let apps = apns_config
            .as_ref()
            .map(|config| config.configs().iter().map(apps::name).collect())
            .unwrap_or_default();
        let android = fcm_config.as_ref().map(FcmConfig::verifier);
        let fcm_apps = fcm_config
            .as_ref()
            .map(|config| {
                config
                    .apps
                    .iter()
                    .map(|app| {
                        (
                            app.package_name.clone(),
                            app.service_account.project_id().to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let apns_senders = apns_config
            .map(Apps::into_senders)
            .transpose()?
            .unwrap_or_default();
        let fcm_senders = fcm_config
            .map(FcmConfig::into_senders)
            .transpose()?
            .unwrap_or_default();

        let previous = dir.join("relay-key-previous.pem");
        let keys = Keyring::new(
            load_secret_key(&dir.join("relay-key.pem"))?,
            previous
                .exists()
                .then(|| load_secret_key(&previous))
                .transpose()?,
        );
        let secret = dir.join("credential-secret");
        let issuer = Issuer::new(read_secret(&secret)?.expose_secret())
            .ok_or(Error::SecretSize { path: secret })?;
        Ok(Self {
            android,
            apps,
            attestations,
            dashboard: read_dashboard_token(&dir.join("dashboard-token"))?,
            environment,
            fcm_apps,
            gateway: DualGateway::new(apns_senders, fcm_senders),
            issuer,
            keys,
            metrics: metrics_token(dir)?,
            platforms,
        })
    }
}

async fn run(options: &Options, store: impl Store) -> Result<()> {
    let Secrets {
        android,
        apps,
        attestations,
        dashboard,
        environment,
        fcm_apps,
        gateway,
        issuer,
        keys,
        metrics,
        platforms,
    } = Secrets::load(&options.secrets)?;
    let relay = Relay::with_verifiers(
        gateway,
        environment,
        issuer,
        keys,
        store,
        Rates::default(),
        attestations,
        android,
    );
    let source = if options.behind_proxy {
        Source::Proxy
    } else {
        Source::Peer
    };
    tokio::spawn(purge(relay.store().clone()));
    if let Some(address) = options.metrics {
        serve_metrics(
            address,
            dashboard::metrics(
                Arc::clone(relay.metrics()),
                Arc::new(Scrapes::open()),
                Source::Peer,
            ),
        )
        .await?;
    }
    let own_token = options.secrets.join(METRICS_TOKEN);
    let scrapes = metrics.map(Scrapes::guarded).map(Arc::new);
    let listener = TcpListener::bind(options.listen)
        .await
        .map_err(|source| Error::Bind {
            address: options.listen,
            source,
        })?;
    if dashboard.is_some() {
        tracing::info!("the dashboard is at /dashboard");
    } else {
        tracing::info!("the dashboard is off: add dashboard-token to the secrets");
    }
    match &scrapes {
        Some(scrapes) if own_token.exists() => {
            tracing::info!("/metrics takes the metrics token");
            tokio::spawn(watch_token(Arc::clone(scrapes), own_token));
        }
        Some(_) => tracing::warn!(
            "/metrics takes the dashboard's token: add metrics-token to the secrets to keep them apart"
        ),
        None => tracing::info!("/metrics is off: add metrics-token to the secrets"),
    }
    let operator = Operator { dashboard, scrapes };
    for app in &apps {
        tracing::info!(platform = "apns", app, "pushes for");
    }
    for (app, project) in &fcm_apps {
        tracing::info!(platform = "fcm", app, project, "pushes for");
    }
    tracing::info!(
        address = %options.listen,
        host = environment.name(),
        platforms,
        apps = apps.len(),
        fcm_apps = fcm_apps.len(),
        "the relay is listening"
    );
    axum::serve(
        listener,
        web::router(relay, source, operator).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stopped())
    .await
    .map_err(Error::Serve)
}

/// Serves `/metrics` alone on `address`, a loopback one.
async fn serve_metrics(address: SocketAddr, app: axum::Router) -> Result<()> {
    let listener = TcpListener::bind(address)
        .await
        .map_err(|source| Error::Bind { address, source })?;
    tracing::info!(%address, "serving /metrics to this machine without a token");
    tokio::spawn(async move {
        let app = app.into_make_service_with_connect_info::<SocketAddr>();
        if let Err(error) = axum::serve(listener, app)
            .with_graceful_shutdown(stopped())
            .await
        {
            tracing::error!(%error, "the metrics server stopped");
        }
    });
    Ok(())
}

/// The file in the secrets that turns `/metrics` on.
const METRICS_TOKEN: &str = "metrics-token";

/// The token `/metrics` takes: `metrics-token`, or for a relay set up
/// before it, `dashboard-token`.
fn metrics_token(dir: &Path) -> Result<Option<Secret>> {
    if let Some(token) = read_metrics_token(&dir.join(METRICS_TOKEN))? {
        return Ok(Some(token));
    }
    read_metrics_token(&dir.join("dashboard-token"))
}

/// The token in the file at `path`, or `None` when there is no file. A file
/// others can read, or a short token, is refused.
pub(crate) fn read_metrics_token(path: &Path) -> Result<Option<Secret>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = read_private(path)?;
    let token = std::str::from_utf8(bytes.expose_secret()).map_err(|_| Error::NotText {
        path: path.to_owned(),
    })?;
    let token = token.trim();
    if token.chars().count() < MIN_TOKEN {
        return Err(sheprd_relay::ops::Error::WeakSecret {
            min: MIN_TOKEN,
            name: "the metrics token",
        }
        .into());
    }
    Ok(Some(Secret::new(token.as_bytes())?))
}

/// Reads the metrics token's file again every [`TOKEN_EVERY`], so it can be
/// changed without a restart.
async fn watch_token(scrapes: Arc<Scrapes>, path: PathBuf) {
    let mut ticks = tokio::time::interval(TOKEN_EVERY);
    ticks.tick().await;
    // Warned once each time reading starts failing, not every turn.
    let mut failing = false;
    loop {
        ticks.tick().await;
        let (scrapes, path) = (Arc::clone(&scrapes), path.clone());
        let reloaded =
            tokio::task::spawn_blocking(move || reload_token(&scrapes, &path, failing)).await;
        match reloaded {
            Ok(now) => failing = now,
            Err(_) => return,
        }
    }
}

/// One look at the metrics token's file, whose token replaces the last. A
/// file that is gone, short, or open to others keeps the last one; whether
/// it did.
pub(crate) fn reload_token(scrapes: &Scrapes, path: &Path, failing: bool) -> bool {
    match read_metrics_token(path) {
        Ok(Some(token)) => {
            scrapes.replace(token);
            false
        }
        Ok(None) => {
            if !failing {
                tracing::warn!("the metrics token file is gone; keeping its last token");
            }
            true
        }
        Err(error) => {
            if !failing {
                tracing::warn!(%error, "the metrics token file is not usable; keeping its last token");
            }
            true
        }
    }
}

/// A secret file's bytes, refusing one others can read.
fn read_private(path: &Path) -> Result<SecretSlice<u8>> {
    let read = |source| Error::SecretRead {
        path: path.to_owned(),
        source,
    };
    if !is_private(&fs::symlink_metadata(path).map_err(read)?) {
        return Err(Error::NotPrivate {
            path: path.to_owned(),
        });
    }
    fs::read(path).map(SecretSlice::from).map_err(read)
}

/// The credential secret, refusing a file others can read or a short one.
pub(crate) fn read_secret(path: &Path) -> Result<SecretSlice<u8>> {
    let owned = || -> PathBuf { path.to_owned() };
    let text = read_private(path)?;
    let hex = text.expose_secret().trim_ascii();
    let bytes: Option<Vec<u8>> = hex
        .chunks(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).ok()?;
            (pair.len() == 2).then(|| u8::from_str_radix(pair, 16).ok())?
        })
        .collect();
    bytes
        .filter(|bytes| bytes.len() >= MIN_SECRET)
        .map(SecretSlice::from)
        .ok_or_else(|| Error::SecretSize { path: owned() })
}

/// The dashboard's account, from the token at `path`, or `None` when there
/// is no file: the dashboard is optional. A file others can read, or a
/// short token, is refused.
pub(crate) fn read_dashboard_token(path: &Path) -> Result<Option<Account>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = read_private(path)?;
    let token = std::str::from_utf8(bytes.expose_secret()).map_err(|_| Error::NotText {
        path: path.to_owned(),
    })?;
    Ok(Some(Account::new(token.trim())?))
}

async fn purge(store: impl Store) {
    let mut ticks = tokio::time::interval(PURGE);
    loop {
        ticks.tick().await;
        if let Err(error) = store.purge(web::now_ms() / 1000).await {
            tracing::warn!(%error, "could not drop expired revocations");
        }
    }
}

/// Resolves on Ctrl-C or, where there is one, `SIGTERM`, which is what
/// `docker stop` sends.
async fn stopped() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
