#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

mod fetch;
mod follow;
mod recovery;

pub(super) fn offered(current: &str, latest: &str) -> Remote {
    Remote {
        phase: Phase::Offered,
        latest: Some(latest.into()),
        current: Some(current.into()),
        detail: None,
    }
}

pub(super) fn remote(phase: Phase, current: &str) -> Remote {
    Remote {
        phase,
        latest: None,
        current: Some(current.into()),
        detail: None,
    }
}

#[test]
fn states_the_command_line_names_map_to_phases() {
    for (state, phase) in [
        ("available", Phase::Offered),
        ("ready", Phase::Offered),
        ("homebrew", Phase::Offered),
        ("restart", Phase::Offered),
        ("checking", Phase::Working(Step::Checking)),
        ("downloading", Phase::Working(Step::Downloading(None))),
        ("installing", Phase::Working(Step::Installing)),
        ("upgrading", Phase::Working(Step::Upgrading)),
        ("restarting", Phase::Working(Step::Restarting)),
        ("cancelling", Phase::Working(Step::Cancelling)),
        ("authorizing", Phase::Authorizing),
        ("rejected", Phase::Rejected),
        ("current", Phase::Current),
        ("disabled", Phase::Off),
        ("error", Phase::Failed),
        ("idle", Phase::Idle),
        // A newer app's state is nothing to show, not an offer.
        ("something-new", Phase::Idle),
    ] {
        assert_eq!(Phase::parse(state, None), phase, "{state}");
    }
}

#[test]
fn settings_banner_tracks_version_gaps_and_offers_but_skips_busy_hosts() {
    use crate::automations::Wanted;
    let mut updates = RemoteUpdates::default();
    let wanted = |name: &str| {
        let target = sheprd_client::ConnectTarget::Ssh {
            target: name.into(),
            session: "default".into(),
        };
        Wanted {
            machine: Machine::of(&target).unwrap(),
            label: name.into(),
            endpoint: None,
            host: Host::new(&target).unwrap(),
        }
    };
    let current = "20261230.10";
    let old = "20261230.9";
    let lagging =
        |updates: &RemoteUpdates, local| updates.lagging_host(local).map(|h| h.label.clone());
    assert!(updates.lagging_host(current).is_none());
    updates.install_for_test(wanted("a"), Ok(remote(Phase::Current, old)));
    assert_eq!(lagging(&updates, current).as_deref(), Some("a"));
    assert!(updates.lagging_host(old).is_none());
    updates.install_for_test(wanted("b"), Ok(remote(Phase::Current, current)));
    assert_eq!(lagging(&updates, old).as_deref(), Some("a"));
    updates.install_for_test(
        wanted("a"),
        Ok(remote(Phase::Working(Step::Installing), old)),
    );
    assert!(updates.lagging_host(current).is_none());
    updates.install_for_test(wanted("a"), Ok(remote(Phase::Current, current)));
    assert!(updates.lagging_host(current).is_none());
    updates.install_for_test(wanted("b"), Ok(offered(current, "20261231.1")));
    assert_eq!(lagging(&updates, current).as_deref(), Some("b"));
}
