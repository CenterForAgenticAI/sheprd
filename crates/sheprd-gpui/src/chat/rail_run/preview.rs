//! The panel three checks share, for the `rail-panels-checks` and
//! `rail-panels-checks-running` previews.

use super::{
    panel::{Check, State, with_check},
    progress::Progress,
};
use sheprd_chat_protocol::RailPanel;
use std::time::Duration;

pub(in crate::chat) fn panel(running: bool) -> Option<RailPanel> {
    let last = if running {
        State::Running
    } else {
        State::Passed
    };
    // i18n: data
    let checks = [
        ("protocol tests", State::Passed, (148, 0), 148, 9), // i18n: data
        ("client tests", State::Failed, (211, 2), 213, 34),  // i18n: data
        (
            "iOS tests",
            last,
            (if running { 86 } else { 320 }, 0),
            320,
            71,
        ), // i18n: data
    ];
    let mut panel = None;
    for (name, state, (passed, failed), total, seconds) in checks {
        let mut progress = Progress::default();
        progress.read(&format!("running {total} tests"));
        for n in 0..passed {
            progress.read(&format!("test session::tests::reconnect_{n} ... ok")); // i18n: data
        }
        for n in 0..failed {
            progress.read(&format!("test socket::tests::closes_{n} ... FAILED")); // i18n: data
        }
        let check = Check {
            name: name.to_owned(),
            state,
            progress,
            elapsed: Duration::from_secs(seconds),
        };
        panel = Some(with_check(panel.as_ref(), "tests", "Tests", &check)); // i18n: data
    }
    panel
}
