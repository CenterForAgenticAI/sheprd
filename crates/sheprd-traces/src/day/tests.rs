#![allow(clippy::unwrap_used)]

use super::*;

mod files;

/// Noon on `day`, so a test does not depend on the machine's time zone.
fn noon(day: &str) -> i64 {
    let day: NaiveDate = day.parse().unwrap();
    Local
        .from_local_datetime(&day.and_hms_opt(12, 0, 0).unwrap())
        .unwrap()
        .timestamp_millis()
}

fn command(at: i64, name: &str) -> Entry {
    Entry {
        at,
        event: Event::Command {
            window: 1,
            name: name.into(),
        },
    }
}
