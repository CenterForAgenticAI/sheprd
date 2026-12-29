//! A chat waiting for free disk space: the chat program reads what is free
//! on the volume holding the chat's folder and wakes the agent once, when at
//! least what it asked for is, as after someone cleaned up build output.
//!
//! As [`crate::load_watch`] does for the CPU and memory, this module owns
//! the words of that update and the row the rail shows.

use std::{fmt, ops::RangeInclusive};

use crate::{
    RailAction, RailComponent, RailListItem, RailPanel, RailTone, load_watch::LIFETIME_HOURS, watch,
};

/// The free space a chat may wait for, in gigabytes of [`GB`] bytes.
pub const FREE_GB: RangeInclusive<u32> = 1..=1_000_000;
/// Bytes in a gigabyte, as disks are sold and Sheprd shows them.
pub const GB: u64 = 1_000_000_000;

/// What the agent is told after the news, on a line of its own.
pub const FOOTER: &str = "This watch has ended. Other agents may have been told at the same \
time, so check disk space again before heavy work; `sheprd chat watch disk --free SIZE` \
waits again.";

/// The one thing a disk watch tells, as it ends. Sizes are in gigabytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiskNews {
    /// `free` is free, at least the `wanted`.
    Freed { free: u32, wanted: u32 },
    /// Less than `wanted` was free for as long as a watch lasts.
    StayedFull { wanted: u32 },
}

impl fmt::Display for DiskNews {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Freed { free, wanted } => write!(
                f,
                "Free disk space is now {free} GB: at least the {wanted} GB this chat waited for."
            ),
            Self::StayedFull { wanted } => write!(
                f,
                "Free disk space is still short: it did not reach {wanted} GB in \
                 {LIFETIME_HOURS} hours."
            ),
        }
    }
}

impl DiskNews {
    /// The news `line` tells, only when it is word for word what
    /// [`Self`] writes.
    pub(crate) fn parse(line: &str) -> Option<Self> {
        let mut numbers = line
            .split(|c: char| !c.is_ascii_digit())
            .filter(|digits| !digits.is_empty())
            .map(|digits| digits.parse().ok());
        let first = numbers.next()??;
        let second = numbers.next()??;
        [
            Self::Freed {
                free: first,
                wanted: second,
            },
            Self::StayedFull { wanted: first },
        ]
        .into_iter()
        .find(|news| news.to_string() == line)
    }
}

/// A chat's disk watch as the rail shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiskListed {
    /// The gigabytes it waits for.
    pub free_gb: u32,
    /// What is free, such as `now 23 GB`.
    pub status: String,
    /// `Warning` while free space cannot be read.
    pub tone: RailTone,
}

const TITLE_START: &str = "Free disk space of ";
const TITLE_END: &str = " GB";

impl DiskListed {
    fn title(&self) -> String {
        format!("{TITLE_START}{}{TITLE_END}", self.free_gb)
    }

    /// The watch on one line, such as `Free disk space of 50 GB  now 23 GB`.
    pub fn line(&self) -> String {
        format!("{}  {}", self.title(), self.status)
    }

    pub(crate) fn row(&self) -> RailListItem {
        RailListItem {
            title: self.title(),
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

/// The disk watch `panels` list, read back from the panel [`watch::panel`]
/// writes.
pub fn listed(panels: &[RailPanel]) -> Option<DiskListed> {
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
            let size = item.title.strip_prefix(TITLE_START)?;
            Some(DiskListed {
                free_gb: size.strip_suffix(TITLE_END)?.parse().ok()?,
                status: item.value.clone().unwrap_or_default(),
                tone: item.dot,
            })
        })
}
