//! How many deliveries the daemon holds at once, counted before one is
//! answered: what GitHub is told was accepted always has a place, and the
//! rest are refused while there is still someone to tell. A delivery holds
//! its place on the way to the daemon, in a coalescing window, and while it
//! waits for its script's run.

use super::QUEUE;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

/// A coalescing window: the script, its trigger, and the key's value.
pub type Window = (String, usize, String);

#[derive(Debug, Default)]
pub struct Admission(Arc<State>);

#[derive(Debug, Default)]
struct State {
    held: AtomicUsize,
    open: Mutex<HashMap<Window, Weak<Place>>>,
}

#[derive(Debug)]
struct Place {
    state: Arc<State>,
    /// Whether newer deliveries for its window may still share it.
    open: AtomicBool,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.state.held.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A delivery's place, given back once every holder dropped it.
#[derive(Clone, Debug, Default)]
pub struct Slot(Option<Arc<Place>>);

/// Two deliveries are the same whatever places they hold.
impl PartialEq for Slot {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Slot {
    /// Ends the sharing: its window is over, and a newer delivery with the
    /// same key is one more to hold.
    pub fn close(&self) {
        if let Some(place) = &self.0 {
            place.open.store(false, Ordering::Relaxed);
        }
    }
}

impl Admission {
    /// A place for a delivery, or `None` when [`QUEUE`] are taken. One for a
    /// `window` still open takes its place over, and is never refused.
    pub fn admit(&self, window: Option<Window>) -> Option<Slot> {
        let mut open = self.0.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|_, place| place.strong_count() > 0);
        if let Some(place) = window
            .as_ref()
            .and_then(|window| open.get(window)?.upgrade())
            .filter(|place| place.open.load(Ordering::Relaxed))
        {
            return Some(Slot(Some(place)));
        }
        // Only counted up here, under the lock.
        if self.0.held.load(Ordering::Relaxed) >= QUEUE {
            return None;
        }
        self.0.held.fetch_add(1, Ordering::Relaxed);
        let place = Arc::new(Place {
            state: self.0.clone(),
            open: AtomicBool::new(true),
        });
        if let Some(window) = window {
            open.insert(window, Arc::downgrade(&place));
        }
        Some(Slot(Some(place)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn places_are_bounded_shared_within_a_window_and_given_back() {
        let admission = Admission::default();
        let window = |key: &str| Some(("/s".to_owned(), 0, key.to_owned()));
        let first = admission.admit(window("a")).unwrap();
        let mut held = (1..QUEUE)
            .map(|_| admission.admit(None).unwrap())
            .collect::<Vec<_>>();
        assert!(admission.admit(None).is_none());
        assert!(admission.admit(window("b")).is_none());
        // A newer one for the open window needs no place of its own.
        let newer = admission.admit(window("a")).unwrap();
        drop(first);
        assert!(admission.admit(None).is_none());
        // Once the window is over, it does.
        newer.close();
        assert!(admission.admit(window("a")).is_none());
        held.pop();
        assert!(admission.admit(window("a")).is_some());
    }
}
