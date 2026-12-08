//! LLM provider plan usage for paired phones:
//! - `GET /api/v2/usage`: returns the desktop app's latest snapshot while
//!   Sheprd is open, or falls back to a quiet local probe via `sheprd-usage`
//!   (loading the saved `[usage]` settings) when the daemon runs without a GUI
//!   window (headless host or quit app).
//! - `POST /api/v2/usage/refresh`: asks the running desktop app to refresh on
//!   its next poll, or runs a fresh quiet local probe when desktop is closed.

use super::{Device, Shared};
use crate::control::usage::{
    MAX_BALANCES, MAX_PROVIDERS, MAX_WINDOWS, Percent, ProviderReading, ProviderUsage,
    UsageBalance, UsageWindow, WindowKind, clean_text,
};
use axum::{Json, extract::State};
use sheprd_usage::{
    Text, UsageConfig,
    model::{Balance, Kind, Report, Section, Window},
    registry,
};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long after desktop's last `Request::Usage` report we consider desktop
/// live enough to take a phone's refresh request.
const DESKTOP_LIVE: Duration = Duration::from_secs(30);
/// How long a desktop snapshot stays served before falling back to a quiet
/// daemon probe when desktop has closed.
const DESKTOP_STALE: Duration = Duration::from_secs(10 * 60);
/// How long a standalone quiet daemon probe is reused on `GET /api/v2/usage`.
const FALLBACK_FRESH: Duration = Duration::from_secs(5 * 60);
/// Minimum spacing between manual fallback refreshes so tapping Refresh
/// repeatedly does not hammer provider APIs.
const MANUAL_SPACING: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Inner {
    desktop: Option<(Instant, ProviderUsage)>,
    refresh_asked: bool,
    fallback: Option<(Instant, ProviderUsage)>,
    fallback_started: Option<Instant>,
}

/// Shared provider usage state owned by `web::State`.
pub(crate) struct Store {
    inner: Mutex<Inner>,
    /// Single-flight gate for standalone quiet reads.
    scan_lock: tokio::sync::Mutex<()>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            scan_lock: tokio::sync::Mutex::new(()),
        }
    }
}

impl Store {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the desktop app's latest snapshot and returns whether a phone
    /// asked to refresh it since the previous report.
    pub(crate) fn report_desktop(&self, snapshot: ProviderUsage, now: Instant) -> bool {
        let mut inner = self.lock();
        inner.desktop = Some((now, snapshot));
        std::mem::take(&mut inner.refresh_asked)
    }

    /// Reads the current snapshot, preferring desktop's report while fresh and
    /// newer than any fallback refresh, otherwise serving or running a quiet
    /// fallback probe.
    async fn read_with(&self, now: Instant, probe: fn() -> ProviderUsage) -> ProviderUsage {
        {
            let inner = self.lock();
            let fallback_at = inner.fallback.as_ref().map(|(at, _)| *at);
            if let Some((at, snapshot)) = &inner.desktop
                && now.saturating_duration_since(*at) < DESKTOP_STALE
                && fallback_at.is_none_or(|fb| *at >= fb)
            {
                let mut out = snapshot.clone();
                if inner.refresh_asked {
                    out.busy = true;
                }
                return out;
            }
            if let Some((at, snapshot)) = &inner.fallback
                && now.saturating_duration_since(*at) < FALLBACK_FRESH
            {
                return snapshot.clone();
            }
        }
        self.scan_fallback(now, false, probe).await
    }

    /// Triggers a refresh: hands it to desktop if desktop is live, otherwise
    /// runs `probe` respecting [`MANUAL_SPACING`] and retires any stale
    /// desktop snapshot so subsequent reads never revert to older numbers.
    async fn refresh_with(&self, now: Instant, probe: fn() -> ProviderUsage) -> ProviderUsage {
        {
            let mut inner = self.lock();
            if let Some((at, snapshot)) = &inner.desktop
                && now.saturating_duration_since(*at) < DESKTOP_LIVE
            {
                let mut out = snapshot.clone();
                inner.refresh_asked = true;
                out.busy = true;
                return out;
            }
            if let Some(started) = inner.fallback_started
                && now.saturating_duration_since(started) < MANUAL_SPACING
                && let Some((_, snapshot)) = &inner.fallback
            {
                return snapshot.clone();
            }
        }
        self.scan_fallback(now, true, probe).await
    }

    async fn scan_fallback(
        &self,
        now: Instant,
        force: bool,
        probe: fn() -> ProviderUsage,
    ) -> ProviderUsage {
        let _guard = self.scan_lock.lock().await;
        {
            let mut inner = self.lock();
            if !force
                && let Some((at, snapshot)) = &inner.fallback
                && now.saturating_duration_since(*at) < FALLBACK_FRESH
            {
                return snapshot.clone();
            }
            if force
                && let Some(started) = inner.fallback_started
                && now.saturating_duration_since(started) < MANUAL_SPACING
                && let Some((_, snapshot)) = &inner.fallback
            {
                return snapshot.clone();
            }
            inner.fallback_started = Some(now);
        }
        let snapshot = tokio::task::spawn_blocking(probe)
            .await
            .unwrap_or_else(|_| ProviderUsage {
                enabled: true,
                updated_ms: None,
                busy: false,
                error: Some("Could not read provider usage".into()),
                providers: Vec::new(),
            });
        let done = Instant::now().max(now);
        let mut inner = self.lock();
        inner.fallback = Some((done, snapshot.clone()));
        // Retire any older desktop snapshot so a subsequent GET does not revert
        // to pre-refresh numbers.
        if inner.desktop.as_ref().is_some_and(|(at, _)| *at <= done) {
            inner.desktop = None;
            inner.refresh_asked = false;
        }
        snapshot
    }
}

/// `GET /api/v2/usage`.
pub(super) async fn get(State(state): State<Shared>, _device: Device) -> Json<ProviderUsage> {
    Json(
        state
            .usage
            .read_with(Instant::now(), read_quiet_local)
            .await,
    )
}

/// `POST /api/v2/usage/refresh`.
pub(super) async fn refresh(State(state): State<Shared>, _device: Device) -> Json<ProviderUsage> {
    Json(
        state
            .usage
            .refresh_with(Instant::now(), read_quiet_local)
            .await,
    )
}

/// Standalone quiet probe on this host when Sheprd desktop is not running:
/// loads saved `[usage]` settings (honoring `show`, `hide_providers`, and
/// `[usage.providers]` credentials) and reads only sign-ins that need no macOS
/// Keychain prompt.
fn read_quiet_local() -> ProviderUsage {
    let config = load_usage_config();
    read_quiet_local_with(&config)
}

fn read_quiet_local_with(config: &UsageConfig) -> ProviderUsage {
    if !config.show {
        return ProviderUsage {
            enabled: false,
            updated_ms: None,
            busy: false,
            error: None,
            providers: Vec::new(),
        };
    }
    let mut providers = Vec::new();
    for provider in registry::all() {
        if providers.len() >= MAX_PROVIDERS {
            break;
        }
        if config.hidden(provider) {
            continue;
        }
        let Some(result) = sheprd_usage::read_quietly(provider, config) else {
            continue;
        };
        let meta = provider.service().meta();
        match result {
            Ok(report) => {
                if report.windows.is_empty() && report.balances.is_empty() {
                    continue;
                }
                providers.push(reading_from_report(provider.id(), meta, &report));
            }
            Err(error) => {
                let Some(name) = clean_text(meta.name) else {
                    continue;
                };
                providers.push(ProviderReading {
                    id: provider.id().to_owned(),
                    name,
                    email: None,
                    plan: None,
                    windows: Vec::new(),
                    balances: Vec::new(),
                    error: clean_text(&error.to_string()),
                    access_needed: false,
                    dashboard_url: meta.dashboard.map(str::to_owned),
                    status_url: meta.status_page.map(str::to_owned),
                });
            }
        }
    }
    ProviderUsage {
        enabled: true,
        updated_ms: system_time_ms(SystemTime::now()),
        busy: false,
        error: None,
        providers,
    }
}

fn settings_path() -> Option<PathBuf> {
    let dir = sheprd_client::local_path::config_dir().ok()?;
    Some(dir.join("config-gpui.toml"))
}

fn load_usage_config() -> UsageConfig {
    let Some(path) = settings_path() else {
        return UsageConfig::default();
    };
    load_usage_config_from(&path)
}

/// Loads the `[usage]` table from `path` and its `.local.toml` overrides (with
/// legacy `herdr/` fallback when neither exists under `sheprd/`), merging
/// tables key by key just as the desktop app does.
fn load_usage_config_from(path: &Path) -> UsageConfig {
    fn read_table(path: &Path) -> Option<toml::Table> {
        let text = sheprd_client::settings_files::read(path).ok()??;
        text.parse().ok()
    }
    let overrides_path = sheprd_client::settings_files::overrides_path(path);
    let new_exists = std::fs::symlink_metadata(&overrides_path).is_ok()
        || std::fs::symlink_metadata(path).is_ok();
    let (base, overrides) = if !new_exists
        && let Some(legacy_dir) = path
            .parent()
            .and_then(sheprd_client::local_path::legacy_config_dir_for)
    {
        let legacy = legacy_dir.join("config-gpui.toml");
        (
            read_table(&legacy),
            read_table(&sheprd_client::settings_files::overrides_path(&legacy)),
        )
    } else {
        (read_table(path), read_table(&overrides_path))
    };

    let mut merged = toml::Table::new();
    for source in [base, overrides].into_iter().flatten() {
        if let Some(toml::Value::Table(usage)) = source.get("usage") {
            merge_tables(&mut merged, usage);
        }
    }
    if merged.is_empty() {
        return UsageConfig::default();
    }
    let explicit_show = merged.get("show").and_then(toml::Value::as_bool);
    // Keep only keys `UsageConfig` understands so a newer desktop's `[usage]`
    // key does not cause `deny_unknown_fields` to discard saved settings.
    const KNOWN_KEYS: &[&str] = &[
        "show",
        "topbar",
        "inline",
        "show_providers",
        "hide_providers",
        "browser_cookies",
        "providers",
    ];
    merged.retain(|key, _| KNOWN_KEYS.contains(&key));
    let mut config: UsageConfig = toml::Value::Table(merged).try_into().unwrap_or_else(|_| {
        let mut fallback = UsageConfig::default();
        if let Some(show) = explicit_show {
            fallback.show = show;
        }
        fallback
    });
    config.retain_known();
    config
}

fn merge_tables(target: &mut toml::Table, overlay: &toml::Table) {
    for (key, value) in overlay {
        match (target.get_mut(key), value) {
            (Some(toml::Value::Table(existing)), toml::Value::Table(incoming)) => {
                merge_tables(existing, incoming);
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn reading_from_report(
    id: &str,
    meta: &sheprd_usage::service::Meta,
    report: &Report,
) -> ProviderReading {
    let extra_limits = report.sections.iter().filter_map(|section| match section {
        Section::Limit(window) => Some(window),
        _ => None,
    });
    let windows: Vec<UsageWindow> = report
        .windows
        .iter()
        .chain(extra_limits)
        .take(MAX_WINDOWS)
        .filter_map(|window| usage_window(id, window))
        .collect();
    let balances: Vec<UsageBalance> = report
        .balances
        .iter()
        .take(MAX_BALANCES)
        .filter_map(|balance| usage_balance(id, balance))
        .collect();
    ProviderReading {
        id: id.to_owned(),
        name: clean_text(meta.name).unwrap_or_else(|| id.to_owned()),
        email: report
            .account
            .email
            .as_ref()
            .and_then(|text| clean_text(&humanize_text(id, text))),
        plan: report
            .account
            .plan
            .as_ref()
            .and_then(|text| clean_text(&humanize_text(id, text))),
        windows,
        balances,
        error: None,
        access_needed: false,
        dashboard_url: meta.dashboard.map(str::to_owned),
        status_url: meta.status_page.map(str::to_owned),
    }
}

fn usage_window(provider_id: &str, window: &Window) -> Option<UsageWindow> {
    let (kind, label) = match &window.kind {
        Kind::Session => (WindowKind::Session, "Session".to_owned()),
        Kind::Daily => (WindowKind::Daily, "Daily".to_owned()),
        Kind::Weekly => (WindowKind::Weekly, "Weekly".to_owned()),
        Kind::Monthly => (WindowKind::Monthly, "Monthly".to_owned()),
        Kind::Named(text) => (WindowKind::Named, humanize_text(provider_id, text)),
    };
    let label = clean_text(&label)?;
    Some(UsageWindow {
        kind,
        label,
        used_percent: Percent::from_f32(window.used),
        resets_at_ms: window.resets_at.and_then(system_time_ms),
        length_seconds: window
            .length
            .map(|duration| duration.as_secs())
            .filter(|secs| *secs > 0),
    })
}

fn usage_balance(provider_id: &str, balance: &Balance) -> Option<UsageBalance> {
    let label = clean_text(&humanize_text(provider_id, &balance.label))?;
    let text = clean_text(&balance.text())?;
    let remaining_percent = balance
        .total
        .filter(|total| *total > 0.0 && total.is_finite())
        .map(|total| Percent::from_f64((balance.amount / total) * 100.0));
    Some(UsageBalance {
        label,
        text,
        remaining_percent,
    })
}

fn system_time_ms(time: SystemTime) -> Option<u64> {
    u64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

/// Converts a `sheprd_usage::Text` without desktop Fluent catalogs: keeps
/// service strings as-is and turns `usage-<provider>-foo-bar` message IDs into
/// readable `Foo bar` text.
fn humanize_text(provider_id: &str, text: &Text) -> String {
    match text {
        Text::Service(raw) => raw.clone(),
        Text::Message { id, .. } => {
            let prefix = format!("usage-{provider_id}-");
            let trimmed = id
                .strip_prefix(&prefix)
                .or_else(|| id.strip_prefix("usage-report-"))
                .or_else(|| id.strip_prefix("usage-"))
                .unwrap_or(id);
            let words = trimmed.replace('-', " ");
            let mut chars = words.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
