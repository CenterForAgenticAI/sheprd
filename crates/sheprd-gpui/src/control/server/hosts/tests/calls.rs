use crate::control::protocol::app::{HostInfo, HostRouteInfo, RouteCandidateInfo};
use sheprd_client::SshCallCount;

fn count(target: &str, feature: &str, last_minute: u64, total: u64) -> SshCallCount {
    SshCallCount {
        target: target.into(),
        feature: feature.into(),
        last_minute,
        total,
        failed: 1,
        unknown: 2,
    }
}

/// A host whose active address is the first of `targets`.
fn host(id: &str, label: &str, targets: &[&str]) -> HostInfo {
    HostInfo {
        id: id.into(),
        label: label.into(),
        status: "online".into(),
        selected: false,
        muted: false,
        tags: Vec::new(),
        update: None,
        update_status: None,
        route: targets.first().map(|target| HostRouteInfo {
            kind: "ssh".into(),
            target: (*target).into(),
            auto: true,
            rtt_ms: None,
            detail: None,
        }),
        routes: targets
            .iter()
            .map(|target| RouteCandidateInfo {
                kind: "ssh".into(),
                target: (*target).into(),
                active: false,
                status: "online".into(),
                rtt_ms: None,
                detail: None,
            })
            .collect(),
    }
}

#[test]
fn a_hosts_addresses_add_up_and_the_busiest_come_first() {
    let hosts = [
        host("local", "Local", &[]),
        host("1", "Studio", &["studio.local", "studio.ts.net"]),
        // Another host of the same name stays apart.
        host("2", "Studio", &["other"]),
    ];
    let calls = super::super::calls::by_host(
        vec![
            count("gone", "gpui/a", 0, 900),
            count("other", "gpui/a", 1, 1),
            count("studio.local", "gpui/a", 2, 50),
            count("studio.local", "gpui/b", 9, 10),
            count("studio.ts.net", "gpui/a", 3, 5),
        ],
        &hosts,
    );
    let seen: Vec<_> = calls
        .iter()
        .map(|host| {
            let tally = &host.tally;
            (
                host.host.as_str(),
                host.targets.join(" "),
                (tally.last_minute, tally.total, tally.failed, tally.unknown),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                "Studio",
                "studio.local studio.ts.net".into(),
                (14, 65, 3, 6)
            ),
            ("Studio", "other".into(), (1, 1, 1, 2)),
            ("gone", "gone".to_owned(), (0, 900, 1, 2)),
        ]
    );
    let features: Vec<_> = calls[0]
        .features
        .iter()
        .map(|feature| (feature.feature.as_str(), feature.tally.total))
        .collect();
    assert_eq!(features, [("gpui/b", 10), ("gpui/a", 55)]);
}
