//! Spreads work that every host does on the same schedule. Hosts connect
//! together at launch and after a network change, so jobs timed from then
//! would otherwise run for all of them on the same frame: a burst of SSH
//! commands and redraws instead of a steady trickle.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::Duration,
};

/// A share in `0.0..1.0`, the same for the same key on every call and
/// spread evenly across keys.
pub(crate) fn share(key: &impl Hash) -> f32 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    u16::try_from(hasher.finish() % 1024).map_or(0., f32::from) / 1024.
}

/// `interval` made a little longer or shorter for `key`, by up to a quarter,
/// keeping the average: hosts read together once soon fall apart.
pub(crate) fn period(key: &impl Hash, interval: Duration) -> Duration {
    interval.mul_f32(0.75 + share(key) / 2.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_keeps_its_share() {
        assert_eq!(share(&"ssh:build-01"), share(&"ssh:build-01"));
        assert!((0.0..1.0).contains(&share(&"ssh:build-01")));
    }

    #[test]
    fn a_period_stays_within_a_quarter() {
        let interval = Duration::from_secs(120);
        for index in 0..40 {
            let period = period(&format!("ssh:host-{index}"), interval);
            assert!(period >= interval.mul_f32(0.75) && period < interval.mul_f32(1.25));
        }
    }

    #[test]
    fn many_hosts_fall_across_the_interval() {
        let mut tenths = [0usize; 10];
        for index in 0..40 {
            let share = share(&format!("ssh:host-{index}"));
            tenths[(share * 10.) as usize] += 1;
        }
        assert!(
            tenths.iter().all(|count| *count < 12),
            "no tenth of the interval takes most hosts: {tenths:?}"
        );
        assert!(
            tenths.iter().filter(|count| **count > 0).count() >= 6,
            "{tenths:?}"
        );
    }
}
