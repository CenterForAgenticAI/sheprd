#![allow(clippy::unwrap_used)]

use super::*;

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
    let t0 = Instant::now();
    assert!(service.poll(false, Vec::new(), t0).is_empty());
    assert!(service.wanted.is_none());

    // Turning it on records wanted time; a brief false tick during a staggered
    // multi-window reload does not drop the worker until RELEASE elapses.
    assert!(service.poll(true, Vec::new(), t0).is_empty());
    assert_eq!(service.wanted, Some(t0));
    assert!(
        service
            .poll(false, Vec::new(), t0 + Duration::from_millis(200))
            .is_empty()
    );
    assert_eq!(service.wanted, Some(t0));

    assert!(service.poll(false, Vec::new(), t0 + RELEASE).is_empty());
    assert!(service.wanted.is_none());
}
