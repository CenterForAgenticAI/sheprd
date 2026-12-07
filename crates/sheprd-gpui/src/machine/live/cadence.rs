//! Adaptive frame pacing and resolution controller for live VM viewers.

use std::time::Duration;

/// Live cadence bounds (ms): fast when active, exponential backoff when idle.
pub(super) const LIVE_FAST_MS: u64 = 450;
pub(super) const LIVE_MAX_IDLE_MS: u64 = 3_000;
/// Slow ("Eco") cadence bounds (ms): minimal CPU and bandwidth.
pub(super) const SLOW_FAST_MS: u64 = 2_500;
pub(super) const SLOW_MAX_IDLE_MS: u64 = 5_000;
/// RTT threshold above which requested frame width shrinks to keep latency low.
const SLOW_RTT: Duration = Duration::from_millis(550);
/// RTT threshold below which requested frame width can grow back.
const QUICK_RTT: Duration = Duration::from_millis(160);

/// Streaming cadence chosen by the viewer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum StreamMode {
    /// Fast adaptive updates (~2 fps polling or 20 fps push when active).
    #[default]
    Live,
    /// Low-bandwidth periodic updates (2.5s active, 5s idle, 480px q=45).
    Slow,
    /// No frames fetched.
    Paused,
}

impl StreamMode {
    pub(crate) fn toggle_speed(self) -> Self {
        match self {
            Self::Live => Self::Slow,
            Self::Slow | Self::Paused => Self::Live,
        }
    }

    pub(crate) fn toggle_pause(self, resume_to: Self) -> Self {
        match self {
            Self::Paused => match resume_to {
                Self::Paused => Self::Live,
                other => other,
            },
            Self::Live | Self::Slow => Self::Paused,
        }
    }
}

/// Adaptive pacing and resolution controller for one live VM viewer.
#[derive(Clone, Debug)]
pub(crate) struct Cadence {
    pub(crate) mode: StreamMode,
    /// Last non-paused mode to restore when resuming.
    pub(crate) resume_mode: StreamMode,
    pub(crate) unchanged_streak: u32,
    pub(crate) width: u32,
    pub(crate) last_activity_seq: u64,
}

impl Default for Cadence {
    fn default() -> Self {
        Self {
            mode: StreamMode::Live,
            resume_mode: StreamMode::Live,
            unchanged_streak: 0,
            width: 640,
            last_activity_seq: 0,
        }
    }
}

impl Cadence {
    pub(crate) fn set_mode(&mut self, mode: StreamMode) {
        if mode != StreamMode::Paused {
            self.resume_mode = mode;
        }
        self.mode = mode;
        self.unchanged_streak = 0;
    }

    /// Target `(width, quality)` for the next frame request, adapted to mode,
    /// expanded height (`tall`), and recent capture RTT.
    pub(crate) fn params(&self, tall: bool) -> (u32, u8) {
        match self.mode {
            StreamMode::Slow => (self.width.min(480).max(256), 45),
            StreamMode::Live | StreamMode::Paused => {
                let cap = if tall { 960 } else { 640 };
                let quality = if tall { 65 } else { 55 };
                (self.width.min(cap).max(256), quality)
            }
        }
    }

    /// Records a completed frame fetch and returns the delay before the next one.
    pub(crate) fn on_frame(
        &mut self,
        changed: bool,
        took: Duration,
        activity_seq: u64,
        tall: bool,
    ) -> Duration {
        let activity_bumped = activity_seq != self.last_activity_seq;
        self.last_activity_seq = activity_seq;
        let max_width = match self.mode {
            StreamMode::Slow => 480,
            StreamMode::Live | StreamMode::Paused => {
                if tall {
                    960
                } else {
                    640
                }
            }
        };
        if took > SLOW_RTT {
            self.width = (self.width * 3 / 4).clamp(256, max_width);
        } else if took < QUICK_RTT {
            self.width = (self.width + 64).clamp(256, max_width);
        }
        if changed || activity_bumped {
            self.unchanged_streak = 0;
        } else {
            self.unchanged_streak = self.unchanged_streak.saturating_add(1);
        }
        self.next_delay()
    }

    /// Delay before the next capture based on current mode and idle streak.
    pub(crate) fn next_delay(&self) -> Duration {
        let (base, max) = match self.mode {
            StreamMode::Live => (LIVE_FAST_MS, LIVE_MAX_IDLE_MS),
            StreamMode::Slow => (SLOW_FAST_MS, SLOW_MAX_IDLE_MS),
            StreamMode::Paused => return Duration::from_secs(60),
        };
        let shift = self.unchanged_streak.min(4);
        let ms = base.saturating_mul(1u64 << shift).min(max);
        Duration::from_millis(ms)
    }
}
