#![allow(clippy::unwrap_used)]

use super::*;

fn checkout(repo_key: &str, branch: &str, path: &str, busy: bool) -> AutoPullCheckout {
    AutoPullCheckout {
        input: Input {
            repo_key: Some(repo_key.into()),
            branch: branch.into(),
            checkout: Some(path.into()),
        },
        busy,
    }
}

#[test]
fn pulled_notice_formats_single_and_multiple_branches() {
    assert_eq!(pulled_notice(&[]), None);

    let one = vec![Pulled {
        repo_key: "/repo/.git".into(),
        branches: vec!["main".into()],
    }];
    let text = pulled_notice(&one).unwrap();
    assert!(text.contains("main"), "{text}");

    let many = vec![
        Pulled {
            repo_key: "/repo-a/.git".into(),
            branches: vec!["main".into(), "feat".into()],
        },
        Pulled {
            repo_key: "/repo-b/.git".into(),
            branches: vec!["develop".into()],
        },
    ];
    let text = pulled_notice(&many).unwrap();
    assert!(text.contains('3'), "{text}");
}

#[test]
fn service_stays_idle_when_disabled_and_releases_after_grace_period() {
    let mut service = AutoPullService::default();
    let win = EntityId::from(1_u64);
    let t0 = Instant::now();
    assert!(service.poll(win, false, Vec::new(), t0).is_empty());
    assert!(service.wanted.is_none());

    // Turning it on records wanted time; a brief false tick during a staggered
    // multi-window reload does not drop the worker until RELEASE elapses.
    assert!(service.poll(win, true, Vec::new(), t0).is_empty());
    assert_eq!(service.wanted, Some(t0));
    assert!(
        service
            .poll(win, false, Vec::new(), t0 + Duration::from_millis(200))
            .is_empty()
    );
    assert_eq!(service.wanted, Some(t0));

    assert!(
        service
            .poll(win, false, Vec::new(), t0 + RELEASE)
            .is_empty()
    );
    assert!(service.wanted.is_none());
    assert!(service.windows.is_empty());
}

#[test]
fn windows_preserve_each_others_busy_checkouts_and_drop_closed_windows() {
    let mut service = AutoPullService::default();
    let win_a = EntityId::from(1_u64);
    let win_b = EntityId::from(2_u64);
    let t0 = Instant::now();

    // Window A reports checkout busy (e.g., running a manual Git action).
    service.windows.insert(
        win_a,
        WindowReport {
            enabled: true,
            checkouts: vec![checkout("/repo/.git", "main", "/repo", true)],
            seen: t0,
        },
    );
    // Window B later reports the same checkout as idle.
    service.windows.insert(
        win_b,
        WindowReport {
            enabled: true,
            checkouts: vec![checkout("/repo/.git", "main", "/repo", false)],
            seen: t0 + Duration::from_millis(50),
        },
    );

    // Combined list keeps Window A's busy checkout alongside Window B's.
    let combined = service.combined_checkouts();
    assert!(
        combined.iter().any(|c| c.busy
            && c.input.branch == "main"
            && c.input.checkout.as_deref() == Some("/repo")),
        "Window B's idle report must not erase Window A's busy checkout"
    );

    // Once Window A closes and RELEASE elapses, only Window B's idle report remains.
    let t1 = t0 + RELEASE + Duration::from_millis(10);
    service.windows.insert(
        win_b,
        WindowReport {
            enabled: true,
            checkouts: vec![checkout("/repo/.git", "main", "/repo", false)],
            seen: t1,
        },
    );
    service
        .windows
        .retain(|_, report| t1.saturating_duration_since(report.seen) < RELEASE);
    assert_eq!(service.windows.len(), 1);
    assert!(!service.combined_checkouts().iter().any(|c| c.busy));
}
