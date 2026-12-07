//! A day of the computer's busy peaks as `GET /api/v2/load/history`
//! answers it, written as the fixture the Swift tests decode.

use super::fixtures::check;
use crate::load::history::{History, Range};

#[test]
fn the_load_history_matches_the_swift_fixture() {
    let mut history = History::default();
    // 2026-02-02 00:00 UTC, in minutes since the epoch.
    let start = 29_500_000;
    for (offset, cpu, memory) in [(0, 20, 55), (60, 85, 60), (90, 30, 62)] {
        history.record(start + offset, cpu, memory);
    }
    check("load_history", &history.view(Range::Day, start + 90));
}
