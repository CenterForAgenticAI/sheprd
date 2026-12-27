//! `host calls`: the SSH commands this app ran, by host and feature. The
//! counts are the whole app's; the window only names the hosts.
use crate::control::protocol::{
    app::HostInfo,
    hosts::{CallTally, FeatureCalls, HostCalls},
};
use sheprd_client::SshCallCount;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

#[derive(Default)]
struct Gathered {
    targets: BTreeSet<String>,
    tally: CallTally,
    features: BTreeMap<String, CallTally>,
}

/// `counts` by host, busiest first, adding up the addresses one host is
/// reached at. A target no host has, such as a removed one's, stands alone.
pub(super) fn by_host(counts: Vec<SshCallCount>, hosts: &[HostInfo]) -> Vec<HostCalls> {
    // Keyed by host ID where there is one: two hosts may share a label.
    let mut gathered: BTreeMap<(Option<&str>, String), Gathered> = BTreeMap::new();
    for count in counts {
        let host = hosts.iter().find(|host| reached_at(host, &count.target));
        let key = host.map_or_else(
            || (None, count.target.clone()),
            |host| (Some(host.id.as_str()), host.label.clone()),
        );
        let tally = CallTally {
            last_minute: count.last_minute,
            total: count.total,
            failed: count.failed,
            unknown: count.unknown,
        };
        let entry = gathered.entry(key).or_default();
        add(&mut entry.tally, &tally);
        add(entry.features.entry(count.feature).or_default(), &tally);
        entry.targets.insert(count.target);
    }
    let mut calls: Vec<HostCalls> = gathered
        .into_iter()
        .map(|((_, host), gathered)| {
            let mut features: Vec<FeatureCalls> = gathered
                .features
                .into_iter()
                .map(|(feature, tally)| FeatureCalls { feature, tally })
                .collect();
            features.sort_by_key(|feature| busiest(&feature.tally));
            HostCalls {
                host,
                targets: gathered.targets.into_iter().collect(),
                tally: gathered.tally,
                features,
            }
        })
        .collect();
    calls.sort_by_key(|host| busiest(&host.tally));
    calls
}

fn reached_at(host: &HostInfo, target: &str) -> bool {
    host.route
        .as_ref()
        .is_some_and(|route| route.target == target)
        || host.routes.iter().any(|route| route.target == target)
}

fn add(sum: &mut CallTally, tally: &CallTally) {
    sum.last_minute += tally.last_minute;
    sum.total += tally.total;
    sum.failed += tally.failed;
    sum.unknown += tally.unknown;
}

/// Sorts by the last minute, then by the total, the most first.
fn busiest(tally: &CallTally) -> Reverse<(u64, u64)> {
    Reverse((tally.last_minute, tally.total))
}
