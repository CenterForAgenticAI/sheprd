//! The capacity history: each host's CPU and memory over days, in steps
//! sized to the range, and whether the host needs replacing.

use serde::{Deserialize, Serialize};

/// The history's finest grain: each half hour keeps its busy peak.
pub const CAPACITY_SLOT_SECONDS: u64 = 30 * 60;
pub const CAPACITY_SLOTS_PER_DAY: u64 = 48;
/// Steps a range is shown in at most; the step grows with the range.
pub const CAPACITY_MOST_STEPS: u64 = 48;
/// Step sizes in slots, smallest first: 30 min, 1 h, 2 h, 4 h, 6 h, 12 h,
/// 1 day, 2 days, 3 days, 1 week.
const LADDER: [u64; 10] = [1, 2, 4, 8, 12, 24, 48, 96, 144, 336];

/// How far back the history is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CapacityRange {
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[default]
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
}

impl CapacityRange {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Quarter];

    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Quarter => "90d",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|range| range.name() == text)
    }

    /// Half-hour slots the range covers.
    pub fn slots(self) -> u64 {
        CAPACITY_SLOTS_PER_DAY
            * match self {
                Self::Day => 1,
                Self::Week => 7,
                Self::Month => 30,
                Self::Quarter => 90,
            }
    }

    /// Slots per step: the smallest that shows the range in at most
    /// [`CAPACITY_MOST_STEPS`].
    pub fn step(self) -> u64 {
        let total = self.slots();
        LADDER
            .into_iter()
            .find(|step| total.div_ceil(*step) <= CAPACITY_MOST_STEPS)
            .unwrap_or(total)
    }

    pub fn steps(self) -> u64 {
        self.slots().div_ceil(self.step())
    }

    pub fn step_seconds(self) -> u64 {
        self.step() * CAPACITY_SLOT_SECONDS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapacityMetric {
    Cpu,
    Memory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapacityVerdict {
    /// Too few days recorded to judge.
    Collecting,
    Headroom,
    Tight,
    Upgrade,
}

/// Why a host got its verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum CapacityReason {
    /// Days recorded so far, of the last 90.
    Collecting {
        days: u32,
    },
    /// The metric reached 90% on `days` of the `of` days recorded in the
    /// last 30.
    Full {
        metric: CapacityMetric,
        days: u32,
        of: u32,
    },
    /// At the pace of the last 90 days, the metric reaches 95% in about
    /// `months`.
    Filling {
        metric: CapacityMetric,
        months: u32,
    },
    /// Busy, but not climbing.
    Steady {
        metric: CapacityMetric,
    },
    Room,
}

/// One host's history over the range, oldest step first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapacityHost {
    /// The endpoint ID and the name the window shows.
    pub id: String,
    pub host: String,
    pub verdict: CapacityVerdict,
    pub reason: CapacityReason,
    /// The level the range's steps stayed under but for their busiest 5%.
    pub cpu_peak: Option<u8>,
    pub memory_peak: Option<u8>,
    /// Each step's busiest half hour, in percent; null where nothing was
    /// recorded.
    pub cpu: Vec<Option<u8>>,
    pub memory: Vec<Option<u8>>,
}

/// `capacity`: every sampled host's history. Boxed in [`super::Reply`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capacity {
    pub range: CapacityRange,
    pub step_seconds: u64,
    /// When the last step ends, in seconds since the Unix epoch.
    pub end: u64,
    pub hosts: Vec<CapacityHost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
