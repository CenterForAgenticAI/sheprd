use super::*;
use crate::usage::{
    Access,
    model::{Account, Balance, Count, Kind, Report, Section, Unit, Window},
    registry,
};
use sheprd_usage::Text;
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn provider_reading_maps_windows_section_limits_and_balances() {
    let provider = registry::find("claude").expect("claude provider");
    let resets = UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    let report = Report::new(
        provider,
        Account {
            email: Some(Text::service("dev@example.com")),
            plan: Some(Text::service("Max")),
        },
        vec![
            Window::new(
                Kind::Session,
                42.5,
                Some(resets),
                Some(Duration::from_secs(5 * 3600)),
            ),
            Window::new(
                Kind::Weekly,
                84.0,
                Some(resets + Duration::from_secs(86_400)),
                Some(Duration::from_secs(7 * 86_400)),
            ),
        ],
    )
    .with_sections([Section::Limit(Window::new(
        Kind::Named(Text::service("Opus")),
        61.0,
        None,
        None,
    ))])
    .with_balances([
        Balance::new(Text::service("Extra"), 12.5, Unit::Currency("USD".into())).out_of(50.0),
    ])
    .with_balances([Balance::new(
        Text::service("Bonus"),
        250.0,
        Unit::Count(Count::Credits),
    )]);

    let reading = Reading {
        provider,
        report: Some(report),
        error: None,
        access: None,
    };

    let wire = provider_reading(&reading).expect("wire reading");
    assert!(wire.valid());
    assert_eq!(wire.id, "claude");
    assert_eq!(wire.name, "Claude");
    assert_eq!(wire.email.as_deref(), Some("dev@example.com"));
    assert_eq!(wire.plan.as_deref(), Some("Max"));
    assert_eq!(wire.windows.len(), 3);
    assert_eq!(wire.windows[0].kind, WindowKind::Session);
    assert_eq!(wire.windows[0].used_percent, Percent::from_f32(42.5));
    assert_eq!(wire.windows[0].resets_at_ms, Some(1_760_000_000_000));
    assert_eq!(wire.windows[0].length_seconds, Some(18_000));
    assert_eq!(wire.windows[1].kind, WindowKind::Weekly);
    assert_eq!(wire.windows[2].kind, WindowKind::Named);
    assert_eq!(wire.windows[2].label, "Opus");
    assert_eq!(wire.balances.len(), 2);
    assert_eq!(wire.balances[0].text, "$12.50 of $50.00");
    assert_eq!(
        wire.balances[0].remaining_percent,
        Some(Percent::from_f32(25.0))
    );
    assert_eq!(wire.balances[1].remaining_percent, None);
    assert!(!wire.access_needed);
}

#[test]
fn keychain_access_needed_omits_raw_error_and_marks_access() {
    let provider = registry::find("claude").expect("claude provider");
    let reading = Reading {
        provider,
        report: None,
        error: Some(Arc::new(sheprd_usage::Error::KeychainAccess)),
        access: Some(Access::Needed),
    };
    let wire = provider_reading(&reading).expect("wire reading");
    assert!(wire.valid());
    assert!(wire.access_needed);
    assert_eq!(wire.error, None);
}
