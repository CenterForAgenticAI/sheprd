//! One host's CPU and memory as half-hour slots: the busy peak of each
//! closed slot, and the histogram of the slot still being sampled.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Half-hour slots kept: 90 days.
pub(crate) const KEEP: u64 = 90 * SLOTS_PER_DAY;
pub(crate) const SLOTS_PER_DAY: u64 = 48;
/// One slot, in seconds.
pub(crate) const SLOT_SECONDS: u64 = 30 * 60;

/// Whole percentages seen in a slot, 0 to 100, so the slot's busy peak is
/// exact however many samples it took.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Histogram(Vec<u32>);

impl Default for Histogram {
    fn default() -> Self {
        Self(vec![0; 101])
    }
}

impl Histogram {
    fn add(&mut self, percent: f32) {
        if !percent.is_finite() {
            return;
        }
        let bin = percent.round().clamp(0., 100.) as usize;
        if let Some(count) = self.0.get_mut(bin) {
            *count = count.saturating_add(1);
        }
    }

    /// The 95th percentile: the level the slot stayed under but for its
    /// briefest spikes. None when nothing was sampled.
    pub(crate) fn peak(&self) -> Option<u8> {
        let total: u64 = self.0.iter().map(|count| u64::from(*count)).sum();
        if total == 0 {
            return None;
        }
        let wanted = (total * 95).div_ceil(100);
        let mut seen = 0;
        for (bin, count) in self.0.iter().enumerate() {
            seen += u64::from(*count);
            if seen >= wanted {
                return u8::try_from(bin).ok();
            }
        }
        Some(100)
    }

    fn valid(&self) -> bool {
        self.0.len() == 101
    }
}

/// The slot still being sampled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Open {
    slot: u64,
    cpu: Histogram,
    memory: Histogram,
}

/// One host's history. Slots are counted in half hours since the Unix
/// epoch, so they mean the same across restarts and time zones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Track {
    /// The slot of the first closed value.
    start: u64,
    cpu: VecDeque<Option<u8>>,
    memory: VecDeque<Option<u8>>,
    #[serde(default)]
    open: Option<Open>,
}

impl Track {
    /// Adds a sample taken in `slot`. True when it closed the previous
    /// slot. A sample older than the open slot, after the clock moved back,
    /// is dropped rather than rewriting the past.
    pub(crate) fn record(&mut self, slot: u64, cpu: Option<f32>, memory: Option<f32>) -> bool {
        let mut closed = false;
        let open = match self.open.take() {
            Some(open) if open.slot == slot => open,
            Some(open) if slot < open.slot => {
                self.open = Some(open);
                return false;
            }
            previous => {
                if let Some(previous) = previous {
                    self.close(&previous);
                    closed = true;
                }
                Open {
                    slot,
                    cpu: Histogram::default(),
                    memory: Histogram::default(),
                }
            }
        };
        let open = self.open.insert(open);
        if let Some(cpu) = cpu {
            open.cpu.add(cpu);
        }
        if let Some(memory) = memory {
            open.memory.add(memory);
        }
        closed
    }

    fn close(&mut self, open: &Open) {
        if self.cpu.is_empty() {
            self.start = open.slot;
        }
        let next = self.start + self.cpu.len() as u64;
        if open.slot < next {
            return;
        }
        let gap = open.slot - next;
        if gap >= KEEP {
            self.cpu.clear();
            self.memory.clear();
            self.start = open.slot;
        } else {
            for _ in 0..gap {
                self.cpu.push_back(None);
                self.memory.push_back(None);
            }
        }
        self.cpu.push_back(open.cpu.peak());
        self.memory.push_back(open.memory.peak());
        while self.cpu.len() as u64 > KEEP {
            self.cpu.pop_front();
            self.memory.pop_front();
            self.start += 1;
        }
    }

    /// The busy peaks of `slot`, the open slot's so far included.
    pub(crate) fn at(&self, slot: u64) -> (Option<u8>, Option<u8>) {
        if let Some(open) = self.open.as_ref().filter(|open| open.slot == slot) {
            return (open.cpu.peak(), open.memory.peak());
        }
        let Some(index) = slot
            .checked_sub(self.start)
            .and_then(|index| usize::try_from(index).ok())
        else {
            return (None, None);
        };
        (
            self.cpu.get(index).copied().flatten(),
            self.memory.get(index).copied().flatten(),
        )
    }

    /// The newest slot with anything recorded.
    pub(crate) fn newest(&self) -> Option<u64> {
        let closed = (!self.cpu.is_empty()).then(|| self.start + self.cpu.len() as u64 - 1);
        closed.max(self.open.as_ref().map(|open| open.slot))
    }

    /// Whether a saved track can be used: equal lengths, at most [`KEEP`]
    /// slots, percentages, and a full histogram.
    pub(crate) fn valid(&self) -> bool {
        let percent = |values: &VecDeque<Option<u8>>| values.iter().flatten().all(|v| *v <= 100);
        self.cpu.len() == self.memory.len()
            && self.cpu.len() as u64 <= KEEP
            && percent(&self.cpu)
            && percent(&self.memory)
            && self
                .open
                .as_ref()
                .is_none_or(|open| open.cpu.valid() && open.memory.valid())
    }
}
