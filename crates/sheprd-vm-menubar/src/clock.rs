//! Times as the person reads them: their time zone, and a 12 or 24 hour clock.

use chrono::{DateTime, TimeDelta, TimeZone, Timelike, Utc};
use std::time::{SystemTime, UNIX_EPOCH};

const HOUR_MS: u64 = 60 * 60 * 1000;

/// Whether the environment's locale is one whose clocks say 5:05 PM.
pub fn locale_is_twelve_hour() -> bool {
    let set = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    ["LC_ALL", "LC_TIME", "LANG"]
        .into_iter()
        .find_map(set)
        .is_some_and(|locale| twelve_hour_in(&locale))
}

fn twelve_hour_in(locale: &str) -> bool {
    /// Where an English locale has a 12 hour clock.
    const REGIONS: [&str; 6] = ["AU", "CA", "IN", "NZ", "PH", "US"];
    let name = locale.split(['.', '@']).next().unwrap_or_default();
    name.strip_prefix("en_")
        .is_some_and(|region| REGIONS.contains(&region))
}

/// Turns the broker's Unix milliseconds into labels.
#[derive(Clone, Copy, Debug)]
pub struct Clock<Tz> {
    pub zone: Tz,
    pub twelve_hour: bool,
}

impl<Tz: TimeZone> Clock<Tz> {
    fn at(&self, ms: u64) -> DateTime<Tz> {
        let utc = i64::try_from(ms)
            .ok()
            .and_then(DateTime::<Utc>::from_timestamp_millis)
            .unwrap_or_default();
        utc.with_timezone(&self.zone)
    }

    /// `17:05`, or `5:05 PM`.
    pub fn time(&self, ms: u64) -> String {
        let at = self.at(ms);
        if self.twelve_hour {
            let (afternoon, hour) = at.hour12();
            let half = if afternoon { "PM" } else { "AM" };
            format!("{hour}:{:02} {half}", at.minute())
        } else {
            format!("{}:{:02}", at.hour(), at.minute())
        }
    }

    /// `17:05:09` today, or `Yesterday 17:05:09`.
    pub fn precise(&self, ms: u64, now_ms: u64) -> String {
        let (minute, second) = (self.moment(ms, now_ms), self.at(ms).second());
        match [" AM", " PM"]
            .into_iter()
            .find_map(|half| Some((minute.strip_suffix(half)?, half)))
        {
            Some((time, half)) => format!("{time}:{second:02}{half}"),
            None => format!("{minute}:{second:02}"),
        }
    }

    /// `Today`, `Yesterday`, or `3 Dec`.
    pub fn day(&self, ms: u64, now_ms: u64) -> String {
        let (day, today) = (self.at(ms).date_naive(), self.at(now_ms).date_naive());
        if day == today {
            "Today".to_owned()
        } else if today.pred_opt() == Some(day) {
            "Yesterday".to_owned()
        } else {
            day.format("%-d %b").to_string()
        }
    }

    /// Midnight at the start of the day `ms` falls in. Where the clocks change
    /// at midnight, the first moment of that day.
    pub fn day_start(&self, ms: u64) -> u64 {
        let midnight = self.at(ms).date_naive().and_time(chrono::NaiveTime::MIN);
        [0, 30, 60, 120]
            .into_iter()
            .find_map(|minutes| {
                self.zone
                    .from_local_datetime(&(midnight + TimeDelta::minutes(minutes)))
                    .earliest()
            })
            .and_then(|start| u64::try_from(start.timestamp_millis()).ok())
            .unwrap_or(ms)
    }

    /// The last whole hour at or before `ms`, on the person's clock.
    pub fn hour_start(&self, ms: u64) -> u64 {
        let at = self.at(ms);
        let into_hour = u64::from(at.minute() * 60 + at.second()) * 1000 + ms % 1000;
        ms.saturating_sub(into_hour.min(HOUR_MS))
    }

    /// `17:05` today, `Yesterday 17:05`, or `3 Dec 17:05`.
    pub fn moment(&self, ms: u64, now_ms: u64) -> String {
        let (day, today) = (self.at(ms).date_naive(), self.at(now_ms).date_naive());
        if day == today {
            self.time(ms)
        } else if today.pred_opt() == Some(day) {
            format!("Yesterday {}", self.time(ms))
        } else {
            format!("{} {}", day.format("%-d %b"), self.time(ms))
        }
    }
}

/// Unix milliseconds now, as the broker stamps its records.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use chrono::FixedOffset;

    fn clock(twelve_hour: bool) -> Clock<FixedOffset> {
        Clock {
            zone: FixedOffset::west_opt(8 * 3600).unwrap(),
            twelve_hour,
        }
    }

    /// 2026-12-21 at `time` in a zone eight hours behind UTC.
    fn at(day: u32, hour: u32, minute: u32) -> u64 {
        let time = clock(false)
            .zone
            .with_ymd_and_hms(2026, 12, day, hour, minute, 9)
            .unwrap();
        u64::try_from(time.timestamp_millis()).unwrap()
    }

    #[test]
    fn a_locale_says_which_clock() {
        assert!(twelve_hour_in("en_US.UTF-8") && twelve_hour_in("en_CA"));
        for other in ["en_GB.UTF-8", "fr_FR.UTF-8", "C.UTF-8", "POSIX", ""] {
            assert!(!twelve_hour_in(other), "{other}");
        }
    }

    #[test]
    fn times_follow_the_persons_zone_and_clock() {
        assert_eq!(clock(false).time(at(21, 17, 5)), "17:05");
        assert_eq!(clock(true).time(at(21, 17, 5)), "5:05 PM");
        assert_eq!(clock(true).time(at(21, 0, 30)), "12:30 AM");
        let now = at(21, 18, 0);
        assert_eq!(clock(true).precise(at(21, 17, 5), now), "5:05:09 PM");
    }

    #[test]
    fn a_day_starts_at_local_midnight_and_an_hour_on_the_hour() {
        let clock = clock(false);
        assert_eq!(clock.day_start(at(21, 17, 5)), at(21, 0, 0) - 9000);
        assert_eq!(clock.hour_start(at(21, 17, 5)), at(21, 17, 0) - 9000);
    }

    #[test]
    fn earlier_days_are_named() {
        let clock = clock(false);
        let now = at(21, 9, 0);
        assert_eq!(clock.moment(at(21, 8, 0), now), "8:00");
        assert_eq!(clock.moment(at(20, 8, 0), now), "Yesterday 8:00");
        assert_eq!(clock.moment(at(3, 8, 0), now), "3 Dec 8:00");
        assert_eq!(clock.day(at(21, 8, 0), now), "Today");
        assert_eq!(clock.day(at(20, 8, 0), now), "Yesterday");
        assert_eq!(clock.day(at(3, 8, 0), now), "3 Dec");
        assert_eq!(clock.precise(at(20, 17, 5), now), "Yesterday 17:05:09");
    }
}
