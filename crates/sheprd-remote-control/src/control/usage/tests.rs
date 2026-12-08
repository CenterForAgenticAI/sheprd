use super::*;

fn sample_usage() -> ProviderUsage {
    ProviderUsage {
        enabled: true,
        updated_ms: Some(1_760_000_000_000),
        busy: false,
        error: None,
        providers: vec![ProviderReading {
            id: "claude".into(),
            name: "Claude".into(),
            email: Some("dev@example.com".into()),
            plan: Some("Max".into()),
            windows: vec![
                UsageWindow {
                    kind: WindowKind::Session,
                    label: "Session".into(),
                    used_percent: Percent::from_f32(72.4),
                    resets_at_ms: Some(1_760_010_000_000),
                    length_seconds: Some(18_000),
                },
                UsageWindow {
                    kind: WindowKind::Weekly,
                    label: "Weekly".into(),
                    used_percent: Percent::from_f32(84.25),
                    resets_at_ms: Some(1_760_300_000_000),
                    length_seconds: Some(604_800),
                },
            ],
            balances: vec![UsageBalance {
                label: "Extra usage".into(),
                text: "$12.50 of $50.00".into(),
                remaining_percent: Some(Percent::from_f32(75.0)),
            }],
            error: None,
            access_needed: false,
            dashboard_url: Some("https://claude.ai/settings/usage".into()),
            status_url: Some("https://status.anthropic.com".into()),
        }],
    }
}

#[test]
fn valid_snapshot_round_trips_json() {
    let usage = sample_usage();
    assert!(usage.valid());
    let json = serde_json::to_string(&usage).unwrap();
    let decoded: ProviderUsage = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, usage);
}

#[test]
fn percent_clamps_and_rejects_out_of_range_wire_values() {
    assert_eq!(Percent::from_f32(-5.0), Percent::ZERO);
    assert_eq!(Percent::from_f32(150.0), Percent::HUNDRED);
    assert_eq!(Percent::from_f32(f32::NAN), Percent::ZERO);
    assert_eq!(Percent::from_f32(42.346).basis_points(), 4235);
    assert!(serde_json::from_str::<Percent>("-0.1").is_err());
    assert!(serde_json::from_str::<Percent>("100.1").is_err());
    assert_eq!(
        serde_json::from_str::<Percent>("84.25").unwrap(),
        Percent::from_f32(84.25)
    );
}

#[test]
fn validation_rejects_duplicate_ids_and_unsafe_urls() {
    let mut dup = sample_usage();
    dup.providers.push(dup.providers[0].clone());
    assert!(!dup.valid());

    let mut bad_url = sample_usage();
    bad_url.providers[0].dashboard_url = Some("javascript:alert(1)".into());
    assert!(!bad_url.valid());

    let mut zero_len = sample_usage();
    zero_len.providers[0].windows[0].length_seconds = Some(0);
    assert!(!zero_len.valid());
}

#[test]
fn clean_text_strips_controls_and_truncates() {
    assert_eq!(clean_text("  \n\t  "), None);
    assert_eq!(clean_text("hello\nworld").as_deref(), Some("hello world"));
    let long = "a".repeat(MAX_TEXT_CHARS + 20);
    let cleaned = clean_text(&long).unwrap();
    assert_eq!(cleaned.chars().count(), MAX_TEXT_CHARS);
    assert!(cleaned.ends_with('…'));
}
