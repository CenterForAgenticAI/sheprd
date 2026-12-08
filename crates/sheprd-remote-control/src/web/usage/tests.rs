use super::*;
use secrecy::ExposeSecret;

fn desktop_snapshot(name: &str) -> ProviderUsage {
    ProviderUsage {
        enabled: true,
        updated_ms: Some(1_760_000_000_000),
        busy: false,
        error: None,
        providers: vec![ProviderReading {
            id: "claude".into(),
            name: name.into(),
            email: Some("me@example.com".into()),
            plan: Some("Max".into()),
            windows: vec![UsageWindow {
                kind: WindowKind::Weekly,
                label: "Weekly".into(),
                used_percent: Percent::from_f32(82.0),
                resets_at_ms: Some(1_760_300_000_000),
                length_seconds: Some(604_800),
            }],
            balances: Vec::new(),
            error: None,
            access_needed: false,
            dashboard_url: None,
            status_url: None,
        }],
    }
}

fn stub_probe() -> ProviderUsage {
    ProviderUsage {
        enabled: true,
        updated_ms: Some(1_760_000_111_000),
        busy: false,
        error: None,
        providers: vec![ProviderReading {
            id: "codex".into(),
            name: "Codex".into(),
            email: None,
            plan: Some("Pro".into()),
            windows: vec![UsageWindow {
                kind: WindowKind::Session,
                label: "Session".into(),
                used_percent: Percent::from_f32(25.0),
                resets_at_ms: None,
                length_seconds: Some(18_000),
            }],
            balances: Vec::new(),
            error: None,
            access_needed: false,
            dashboard_url: None,
            status_url: None,
        }],
    }
}

#[tokio::test]
async fn desktop_snapshot_is_served_and_refresh_handshakes_once() {
    let store = Store::default();
    let now = Instant::now();
    assert!(!store.report_desktop(desktop_snapshot("Claude"), now));

    let read = store.read_with(now, stub_probe).await;
    assert_eq!(read.providers.len(), 1);
    assert_eq!(read.providers[0].id, "claude");
    assert!(!read.busy);

    let refreshed = store.refresh_with(now, stub_probe).await;
    assert!(refreshed.busy);
    // Next desktop report picks up the refresh request once.
    assert!(store.report_desktop(desktop_snapshot("Claude"), now));
    assert!(!store.report_desktop(desktop_snapshot("Claude"), now));
}

#[tokio::test]
async fn falls_back_to_quiet_probe_when_desktop_is_absent_or_stale() {
    let store = Store::default();
    let now = Instant::now();

    let first = store.read_with(now, stub_probe).await;
    assert_eq!(first.providers.len(), 1);
    assert_eq!(first.providers[0].id, "codex");

    // Stale desktop snapshot also falls back to quiet probe.
    store.report_desktop(desktop_snapshot("Claude"), now);
    let later = now + DESKTOP_STALE + Duration::from_secs(1);
    let after_stale = store.read_with(later, stub_probe).await;
    assert_eq!(after_stale.providers[0].id, "codex");
}

#[tokio::test]
async fn fallback_refresh_retires_older_desktop_snapshot_so_reads_do_not_revert() {
    let store = Store::default();
    let t0 = Instant::now();
    store.report_desktop(desktop_snapshot("Claude"), t0);

    // Desktop stopped reporting > DESKTOP_LIVE ago, but < DESKTOP_STALE.
    let t_refresh = t0 + DESKTOP_LIVE + Duration::from_secs(30);
    let refreshed = store.refresh_with(t_refresh, stub_probe).await;
    assert_eq!(refreshed.providers[0].id, "codex");

    // A subsequent GET must keep the fresh fallback reading rather than
    // reverting to the older desktop snapshot.
    let read = store
        .read_with(t_refresh + Duration::from_secs(1), stub_probe)
        .await;
    assert_eq!(read.providers[0].id, "codex");
}

#[test]
fn load_usage_config_merges_overrides_and_honors_show_hide_and_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let local = dir.path().join("config-gpui.local.toml");
    std::fs::write(
        &base,
        r#"
[usage]
show = true
hide_providers = ["codex"]

[usage.providers.openrouter]
api_key = "base-key"
"#,
    )
    .unwrap();
    std::fs::write(
        &local,
        r#"
[usage]
show = false
hide_providers = ["claude"]
future_unknown_key = true

[usage.providers.openrouter]
api_key = "override-key"
"#,
    )
    .unwrap();

    let config = load_usage_config_from(&base);
    assert!(!config.show);
    let claude = registry::find("claude").unwrap();
    let codex = registry::find("codex").unwrap();
    let openrouter = registry::find("openrouter").unwrap();
    assert!(config.hidden(claude));
    assert!(!config.hidden(codex));
    assert_eq!(
        config
            .settings(openrouter)
            .and_then(|s| s.get("api_key"))
            .map(ExposeSecret::expose_secret),
        Some("override-key")
    );

    // When `show = false`, fallback skips all probes and returns `enabled: false`.
    let disabled = read_quiet_local_with(&config);
    assert!(!disabled.enabled);
    assert!(disabled.providers.is_empty());
}

#[test]
fn humanize_text_keeps_service_and_cleans_message_ids() {
    assert_eq!(humanize_text("claude", &Text::service("Opus")), "Opus");
    assert_eq!(
        humanize_text("venice", &Text::message("usage-venice-diem-allocation")),
        "Diem allocation"
    );
    assert_eq!(
        humanize_text("openrouter", &Text::message("usage-report-credits-left")),
        "Credits left"
    );
}
