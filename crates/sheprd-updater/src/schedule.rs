//! When to look for a release without being asked.
use super::{
    Error, Product,
    product::{HOUR, MINUTE},
};
use std::time::{Duration, Instant, SystemTime};

/// The first retry of a check that failed, doubled each time up to an hour.
/// An app opened at login often asks before the network is up. A failed check
/// ends at its first refused request, so an hour of these stays far below the
/// 60 GitHub allows an address.
const FIRST_RETRY: Duration = MINUTE.saturating_mul(5);

pub(crate) struct Schedule {
    product: Product,
    since: Instant,
    /// `since` by the clock that goes on while the computer sleeps.
    since_wall: SystemTime,
    wait: Duration,
    failures: u32,
}

impl Schedule {
    pub(crate) fn new(product: Product) -> Self {
        Self {
            product,
            since: Instant::now(),
            since_wall: SystemTime::now(),
            wait: product.check_interval(),
            failures: 0,
        }
    }

    /// The updater began something: the next look is a full interval away.
    pub(crate) fn restart(&mut self) {
        self.since = Instant::now();
        self.since_wall = SystemTime::now();
        self.wait = self.product.check_interval();
    }

    /// Look as soon as possible.
    pub(crate) fn hurry(&mut self) {
        self.wait = Duration::ZERO;
    }

    pub(crate) fn succeeded(&mut self) {
        self.failures = 0;
    }

    /// Sheprd looks every hour anyway. Sheprd VM would stay behind for a day.
    pub(crate) fn failed(&mut self, error: &Error) {
        self.wait = match (self.product, error) {
            (Product::Sheprd, _) => return,
            // GitHub counts by the hour.
            (Product::Vm, Error::RateLimited { .. }) => HOUR,
            (Product::Vm, _) => FIRST_RETRY
                .saturating_mul(2u32.saturating_pow(self.failures))
                .min(HOUR),
        };
        self.failures = self.failures.saturating_add(1);
    }

    pub(crate) fn due(&self) -> bool {
        self.due_at(Instant::now(), SystemTime::now())
    }

    /// `Instant` stands still while a Mac sleeps, which makes a day of a
    /// laptop's use last a week. Sheprd's hour may, as it always has. Either
    /// clock will do for Sheprd VM, since the other can be set back.
    fn due_at(&self, now: Instant, wall: SystemTime) -> bool {
        let awake = now.saturating_duration_since(self.since) >= self.wait;
        match self.product {
            Product::Sheprd => awake,
            Product::Vm => {
                awake
                    || wall
                        .duration_since(self.since_wall)
                        .is_ok_and(|passed| passed >= self.wait)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_asleep_counts_for_the_vm_app_only() {
        for (product, expected) in [(Product::Vm, true), (Product::Sheprd, false)] {
            let schedule = Schedule::new(product);
            let asleep = schedule.since_wall + HOUR * 24;
            assert_eq!(schedule.due_at(schedule.since, asleep), expected);
            assert!(!schedule.due_at(schedule.since, schedule.since_wall));
            // A clock set back does not put the next look off.
            let awake = schedule.since + HOUR * 24;
            assert!(schedule.due_at(awake, SystemTime::UNIX_EPOCH));
        }
    }

    #[test]
    fn a_failed_check_is_retried_soon_but_less_and_less_often() {
        let mut schedule = Schedule::new(Product::Vm);
        let waits: Vec<_> = (0..6)
            .map(|_| {
                schedule.restart();
                schedule.failed(&Error::HttpStatus(503));
                schedule.wait.as_secs() / 60
            })
            .collect();
        assert_eq!(waits, [5, 10, 20, 40, 60, 60]);

        schedule.succeeded();
        schedule.failed(&Error::RateLimited { reset: None });
        assert_eq!(schedule.wait, HOUR);
        // Whatever begins next is followed by a day of rest.
        schedule.restart();
        assert_eq!(schedule.wait, HOUR * 24);

        let mut desktop = Schedule::new(Product::Sheprd);
        desktop.failed(&Error::HttpStatus(503));
        assert_eq!(desktop.wait, HOUR);
    }
}
