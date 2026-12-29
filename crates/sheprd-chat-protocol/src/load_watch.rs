//! A chat waiting for its computer to be less busy: the chat program samples
//! CPU or memory use on its own and wakes the agent once, when the average
//! falls below what the agent asked for, so a heavy build can wait without
//! polling.
//!
//! This module owns the words of that update and the row the rail shows, so
//! what the program writes is what [`crate::Automatic`] and
//! `sheprd chat watch list` read back.

use std::{fmt, ops::RangeInclusive};

use crate::{Automatic, RailAction, RailComponent, RailListItem, RailPanel, RailTone, watch};

/// What a chat waits for less use of.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Metric {
    /// The share of all cores busy.
    Cpu,
    /// The share of memory in use, without caches the system can drop.
    Memory,
}

impl Metric {
    pub const ALL: [Self; 2] = [Self::Cpu, Self::Memory];

    /// Its name in commands and their JSON.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|metric| metric.id() == id)
    }

    /// How a sentence names it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => "memory",
        }
    }

    /// How its rail row opens.
    const fn title(self) -> &'static str {
        match self {
            Self::Cpu => "CPU below ",
            Self::Memory => "Memory below ",
        }
    }

    /// How its news opens.
    const fn subject(self) -> &'static str {
        match self {
            Self::Cpu => "CPU load",
            Self::Memory => "Memory use",
        }
    }

    /// The kind of update that tells its news.
    pub const fn automatic(self) -> Automatic {
        match self {
            Self::Cpu => Automatic::Cpu,
            Self::Memory => Automatic::Memory,
        }
    }

    /// What the agent is told after the news, on a line of its own.
    pub const fn footer(self) -> &'static str {
        match self {
            Self::Cpu => {
                "This watch has ended. Other agents may have been told at the same \
                 time, so check the load again before heavy work; `sheprd chat watch cpu --below \
                 PERCENT` waits again."
            }
            Self::Memory => {
                "This watch has ended. Other agents may have been told at the same \
                 time, so check memory again before heavy work; `sheprd chat watch memory --below \
                 PERCENT` waits again."
            }
        }
    }
}

/// The percentages of use a chat may wait for.
pub const BELOW: RangeInclusive<u8> = 1..=99;
/// How long use may be averaged over, in seconds.
pub const SECONDS: RangeInclusive<u32> = 10..=3600;
/// How long it is averaged over unless the agent says.
pub const DEFAULT_SECONDS: u32 = 30;
/// How long a chat waits before it is told that use stayed high.
pub const LIFETIME_HOURS: u32 = 24;

/// The one thing a load watch tells, as it ends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadNews {
    /// Use of `metric` averaged `average` percent over `seconds`, under `below`.
    Fell {
        metric: Metric,
        average: u8,
        seconds: u32,
        below: u8,
    },
    /// It never averaged under `below` for as long as a watch lasts.
    StayedBusy { metric: Metric, below: u8 },
}

impl fmt::Display for LoadNews {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fell {
                metric,
                average,
                seconds,
                below,
            } => write!(
                f,
                "{} is now {average}%, averaged over {seconds} seconds: \
                 below the {below}% this chat waited for.",
                metric.subject()
            ),
            Self::StayedBusy { metric, below } => write!(
                f,
                "{} is still high: it did not fall below {below}% in {LIFETIME_HOURS} hours.",
                metric.subject()
            ),
        }
    }
}

impl LoadNews {
    /// The news `line` tells, only when it is word for word what
    /// [`Self`] writes.
    pub(crate) fn parse(line: &str) -> Option<Self> {
        let metric = Metric::ALL
            .into_iter()
            .find(|metric| line.starts_with(metric.subject()))?;
        let mut numbers = line
            .split(|c: char| !c.is_ascii_digit())
            .filter(|digits| !digits.is_empty());
        let first = numbers.next()?.parse().ok()?;
        let second = numbers.next()?.parse().ok()?;
        let news = match numbers.next() {
            Some(below) => Self::Fell {
                metric,
                average: first,
                seconds: second,
                below: below.parse().ok()?,
            },
            None => Self::StayedBusy {
                metric,
                below: first,
            },
        };
        (news.to_string() == line).then_some(news)
    }
}

/// One of a chat's load watches as the rail shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadListed {
    pub metric: Metric,
    /// The percentage it waits for use to fall below.
    pub below: u8,
    /// Where use stands, such as `now 83%`.
    pub status: String,
    /// `Warning` while use cannot be read.
    pub tone: RailTone,
}

impl LoadListed {
    /// The watch on one line, such as `CPU below 40%  now 83%`.
    pub fn line(&self) -> String {
        format!("{}{}%  {}", self.metric.title(), self.below, self.status)
    }

    pub(crate) fn row(&self) -> RailListItem {
        RailListItem {
            title: format!("{}{}%", self.metric.title(), self.below),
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

/// The load watches `panels` list, read back from the panel [`watch::panel`]
/// writes.
pub fn listed(panels: &[RailPanel]) -> Vec<LoadListed> {
    let Some(panel) = panels.iter().find(|panel| panel.id == watch::PANEL_ID) else {
        return Vec::new();
    };
    panel
        .body
        .iter()
        .filter_map(|component| match component {
            RailComponent::List { items, .. } => Some(items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| {
            let (metric, below) = Metric::ALL.into_iter().find_map(|metric| {
                let below = item.title.strip_prefix(metric.title())?;
                Some((metric, below.strip_suffix('%')?.parse().ok()?))
            })?;
            Some(LoadListed {
                metric,
                below,
                status: item.value.clone().unwrap_or_default(),
                tone: item.dot,
            })
        })
        .collect()
}
