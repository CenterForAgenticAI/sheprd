//! A chat waiting for its computer to be less busy: the chat program samples
//! CPU use on its own and wakes the agent once, when the average falls below
//! what the agent asked for, so a heavy build can wait without polling.
//!
//! This module owns the words of that update and the row the rail shows, so
//! what the program writes is what [`crate::Automatic`] and
//! `sheprd chat watch list` read back.

use std::{fmt, ops::RangeInclusive};

use crate::{RailAction, RailComponent, RailListItem, RailPanel, RailTone, watch};

/// The percentages of all cores a chat may wait for.
pub const BELOW: RangeInclusive<u8> = 1..=99;
/// How long CPU use may be averaged over, in seconds.
pub const SECONDS: RangeInclusive<u32> = 10..=3600;
/// How long it is averaged over unless the agent says.
pub const DEFAULT_SECONDS: u32 = 30;
/// How long a chat waits before it is told that the CPU stayed busy.
pub const LIFETIME_HOURS: u32 = 24;

/// What the agent is told after the news, on a line of its own.
pub const FOOTER: &str = "This watch has ended. Other agents may have been told at the same \
time, so check the load again before heavy work; `sheprd chat watch cpu --below PERCENT` \
waits again.";

/// The one thing a CPU watch tells, as it ends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CpuNews {
    /// CPU use averaged `average` percent over `seconds`, under `below`.
    Fell {
        average: u8,
        seconds: u32,
        below: u8,
    },
    /// It never averaged under `below` for as long as a watch lasts.
    StayedBusy { below: u8 },
}

impl fmt::Display for CpuNews {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fell {
                average,
                seconds,
                below,
            } => write!(
                f,
                "CPU load is now {average}%, averaged over {seconds} seconds: \
                 below the {below}% this chat waited for."
            ),
            Self::StayedBusy { below } => write!(
                f,
                "CPU load is still high: it did not fall below {below}% in {LIFETIME_HOURS} hours."
            ),
        }
    }
}

impl CpuNews {
    /// The news `line` tells, only when it is word for word what
    /// [`Self`] writes.
    pub(crate) fn parse(line: &str) -> Option<Self> {
        let mut numbers = line
            .split(|c: char| !c.is_ascii_digit())
            .filter(|digits| !digits.is_empty());
        let first = numbers.next()?.parse().ok()?;
        let second = numbers.next()?.parse().ok()?;
        let news = match numbers.next() {
            Some(below) => Self::Fell {
                average: first,
                seconds: second,
                below: below.parse().ok()?,
            },
            None => Self::StayedBusy { below: first },
        };
        (news.to_string() == line).then_some(news)
    }
}

/// A chat's CPU watch as the rail shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CpuListed {
    /// The percentage it waits for CPU use to fall below.
    pub below: u8,
    /// Where CPU use stands, such as `now 83%`.
    pub status: String,
    /// `Warning` while CPU use cannot be read.
    pub tone: RailTone,
}

const TITLE_START: &str = "CPU below ";

impl CpuListed {
    pub(crate) fn row(&self) -> RailListItem {
        RailListItem {
            title: format!("{TITLE_START}{}%", self.below),
            subtitle: None,
            dot: self.tone,
            value: Some(self.status.clone()),
            spark: None,
            badge: None,
            action: None::<RailAction>,
            mono: false,
        }
    }
}

/// The CPU watch `panels` list, read back from the panel [`watch::panel`]
/// writes.
pub fn listed(panels: &[RailPanel]) -> Option<CpuListed> {
    let panel = panels.iter().find(|panel| panel.id == watch::PANEL_ID)?;
    panel
        .body
        .iter()
        .filter_map(|component| match component {
            RailComponent::List { items, .. } => Some(items),
            _ => None,
        })
        .flatten()
        .find_map(|item| {
            let below = item.title.strip_prefix(TITLE_START)?.strip_suffix('%')?;
            Some(CpuListed {
                below: below.parse().ok()?,
                status: item.value.clone().unwrap_or_default(),
                tone: item.dot,
            })
        })
}
