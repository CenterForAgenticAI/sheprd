//! How many masters may sign in at once. With many saved hosts, every master
//! starts together at launch and after a network change. A security key that
//! needs a touch per login serves one request at a time, so dozens of logins
//! waiting on it would each run out their own [`super::READY_TIMEOUT`]
//! together. Held to a few at a time, each login's clock starts when its turn
//! comes, so touching the key one host after another always succeeds, and a
//! burst of `ssh` processes never all start on one frame. Relay hosts sign in
//! with Sheprd's own key and never wait here.

use std::sync::{Condvar, Mutex, PoisonError};

/// Masters signing in at once. Logins needing no touch take well under a
/// second each, so even dozens of hosts are all up within a few seconds.
pub(super) const SIGN_INS: usize = 4;

#[derive(Debug)]
pub(super) struct Gate {
    busy: Mutex<usize>,
    freed: Condvar,
    limit: usize,
}

impl Gate {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            busy: Mutex::new(0),
            freed: Condvar::new(),
            limit: limit.max(1),
        }
    }

    /// Waits for a turn to sign in, which lasts until the turn is dropped.
    pub(super) fn enter(&self) -> Turn<'_> {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        while *busy >= self.limit {
            busy = self
                .freed
                .wait(busy)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *busy += 1;
        Turn(self)
    }
}

pub(super) struct Turn<'a>(&'a Gate);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut busy = self.0.busy.lock().unwrap_or_else(PoisonError::into_inner);
        *busy = busy.saturating_sub(1);
        self.0.freed.notify_one();
    }
}
