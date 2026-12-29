//! How fast something opens and closes, and along which curve.

use super::{ENTER, LEAVE};
use std::time::{Duration, Instant};

/// How long a [`Pace::Glide`] takes, either way.
const GLIDE: Duration = Duration::from_millis(300);

/// The glide's timing curve: CSS's `cubic-bezier(.4, 0, .2, 1)`, by the
/// horizontal place of its two handles. Their vertical places are 0 and 1.
const HANDLES: (f32, f32) = (0.4, 0.2);

/// Halvings that bring a parameter of the curve well under a pixel's worth.
const HALVINGS: u32 = 18;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Pace {
    /// Starts at once and eases out, leaving a little quicker than it came:
    /// for small things that appear and go.
    #[default]
    Brisk,
    /// Eases in and out, as long one way as the other: for a large surface
    /// whose edge the eye follows.
    Glide,
}

impl Pace {
    /// How long opening, or closing, takes.
    pub(super) fn length(self, open: bool) -> Duration {
        match (self, open) {
            (Self::Brisk, true) => ENTER,
            (Self::Brisk, false) => LEAVE,
            (Self::Glide, _) => GLIDE,
        }
    }

    /// How far a motion begun at `since` has come, `None` once it is done.
    pub(super) fn progress(self, since: Instant, now: Instant, open: bool) -> Option<f32> {
        let length = self.length(open).as_secs_f32();
        let k = now.saturating_duration_since(since).as_secs_f32() / length;
        (k < 1.).then(|| self.eased(k))
    }

    fn eased(self, time: f32) -> f32 {
        let time = time.clamp(0., 1.);
        match self {
            Self::Brisk => 1. - (1. - time).powi(3),
            Self::Glide => rise(solve(run, time)),
        }
    }

    /// The share of the time by which it has come as far as `done`.
    pub(super) fn uneased(self, done: f32) -> f32 {
        let done = done.clamp(0., 1.);
        match self {
            Self::Brisk => 1. - (1. - done).cbrt(),
            Self::Glide => run(solve(rise, done)),
        }
    }
}

/// The glide curve's horizontal place at `t`: time.
fn run(t: f32) -> f32 {
    let u = 1. - t;
    3. * u * u * t * HANDLES.0 + 3. * u * t * t * HANDLES.1 + t * t * t
}

/// Its vertical place at `t`: how far the motion has come.
fn rise(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

/// The parameter at which `curve`, which only rises over 0 to 1, reaches
/// `value`.
fn solve(curve: fn(f32) -> f32, value: f32) -> f32 {
    if value <= 0. || value >= 1. {
        return value.clamp(0., 1.);
    }
    let (mut low, mut high) = (0., 1.);
    for _ in 0..HALVINGS {
        let middle = (low + high) / 2.;
        if curve(middle) < value {
            low = middle;
        } else {
            high = middle;
        }
    }
    (low + high) / 2.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::Toggle;

    #[test]
    fn each_pace_undoes_its_own_ease() {
        for pace in [Pace::Brisk, Pace::Glide] {
            assert_eq!((pace.eased(0.), pace.eased(1.)), (0., 1.));
            for step in 1..20 {
                let time = step as f32 / 20.;
                let back = pace.uneased(pace.eased(time));
                assert!((back - time).abs() < 0.005, "{pace:?} {time} {back}");
            }
        }
    }

    #[test]
    fn a_glide_starts_and_ends_gently() {
        let start = Pace::Glide.eased(0.1);
        let end = 1. - Pace::Glide.eased(0.9);
        assert!(start < 0.04 && end < 0.02, "{start} {end}");
        assert!(Pace::Glide.eased(0.5) > 0.7);
    }

    #[test]
    fn a_glide_reverses_from_where_it_is() {
        let start = Instant::now();
        let mut toggle = Toggle::default();
        toggle.set_at(true, start, false, Pace::Glide);
        let turn = start + GLIDE / 3;
        let before = toggle.shown(turn);
        toggle.set_at(false, turn, false, Pace::Glide);
        let after = toggle.shown(turn);
        assert!((before - after).abs() < 0.01, "{before} {after}");
        assert!(toggle.moving(turn));
        assert!(!toggle.moving(turn + GLIDE));
    }
}
