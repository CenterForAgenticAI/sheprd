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
