//! A chat's time limit: the moment the chat program itself stops its agent,
//! whatever the agent is doing. The program enforces it, not a client, so it
//! holds with every window closed; clients only count down to it.

use serde::{Deserialize, Serialize};

/// The shortest limit, in seconds.
pub const MIN_SECONDS: u32 = 10;
/// The longest limit, in seconds: a week.
pub const MAX_SECONDS: u32 = 7 * 24 * 60 * 60;

/// The seconds at the end that countdowns show in red.
pub const LAST_SECONDS: u64 = 60;

/// When the chat stops, or that it did.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TimeLimit {
    /// The wall clock of the chat's computer, in milliseconds since the Unix
    /// epoch, at which the agent is stopped.
    pub ends_ms: u64,
    /// The time is up. The agent stays stopped until the person writes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reached: bool,
}

impl TimeLimit {
    /// Whole seconds left at `now_ms`, counting a started second as one.
    pub const fn left(&self, now_ms: u64) -> u64 {
        self.ends_ms.saturating_sub(now_ms).div_ceil(1000)
    }

    /// Whether `left` seconds of a running limit are few enough to warn of.
    pub const fn ends_soon(&self, left: u64) -> bool {
        !self.reached && left <= LAST_SECONDS
    }
}

/// Reads a limit such as `45m`, `1h`, or `1h30m`, in seconds; `None` when it
/// is not one, or outside [`MIN_SECONDS`] to [`MAX_SECONDS`].
pub fn parse(text: &str) -> Option<u32> {
    let (mut total, mut number) = (0_u32, None::<u32>);
    // Units go from large to small, each at most once.
    let mut last = u32::MAX;
    for letter in text.chars() {
        if let Some(digit) = letter.to_digit(10) {
            number = Some(number.unwrap_or(0).checked_mul(10)?.checked_add(digit)?);
            continue;
        }
        let unit = match letter.to_ascii_lowercase() {
            'd' => 24 * 60 * 60,
            'h' => 60 * 60,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        if unit >= last {
            return None;
        }
        last = unit;
        total = total.checked_add(number.take()?.checked_mul(unit)?)?;
    }
    (number.is_none() && (MIN_SECONDS..=MAX_SECONDS).contains(&total)).then_some(total)
}

/// `seconds` as a clock counts them down: `59:07`, or `1:00:00`.
pub fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_limits_people_write_and_nothing_else() {
        for (text, seconds) in [
            ("1h", 3600),
            ("45m", 2700),
            ("1h30m", 5400),
            ("90M", 5400),
            ("10s", 10),
            ("7d", MAX_SECONDS),
        ] {
            assert_eq!(parse(text), Some(seconds), "{text}");
        }
        for text in [
            "",
            "1",
            "h",
            "0m",
            "9s",
            "8d",
            "1h30",
            "30m1h",
            "1h1h",
            "-1h",
            "1.5h",
            "1 h",
            "99999999999h",
            "soon",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn counts_down_to_zero_and_no_further() {
        let limit = TimeLimit {
            ends_ms: 10_000,
            reached: false,
        };
        assert_eq!(limit.left(0), 10);
        assert_eq!(limit.left(9_001), 1);
        assert_eq!(limit.left(10_000), 0);
        assert_eq!(limit.left(20_000), 0);
        assert!(!limit.ends_soon(61));
        assert!(limit.ends_soon(60));
        let reached = TimeLimit {
            reached: true,
            ..limit
        };
        assert!(!reached.ends_soon(0));
        assert_eq!(clock(3600), "1:00:00");
        assert_eq!(clock(3599), "59:59");
        assert_eq!(clock(7), "0:07");
    }
}
