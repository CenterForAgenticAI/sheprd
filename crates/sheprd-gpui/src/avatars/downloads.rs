//! Downloads of owners' pictures, each made once and shared by every checkout
//! of that owner. One that failed is tried again, so starting offline does not
//! leave letter tiles until the app restarts.
use super::{Checkout, Results};
use gpui::Image;
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

/// The longest wait between two tries. Each failure doubles the wait up to
/// this, so an owner without a picture costs few requests.
const MAX_WAIT: Duration = Duration::from_secs(15 * 60);

enum Owner {
    Ready(Arc<Image>),
    Failed {
        waiting: Vec<Checkout<String>>,
        wait: Duration,
        retry_at: Instant,
    },
}

/// Serves `network` until its senders or the UI end are gone. A failed
/// download is tried again after `first_wait`, then ever less often.
pub(super) fn run(
    network: &mpsc::Receiver<(Checkout<String>, String)>,
    updated: &Results,
    first_wait: Duration,
    mut fetch: impl FnMut(&str) -> Option<Arc<Image>>,
) {
    let mut owners = HashMap::new();
    loop {
        let next = owners.values().filter_map(Owner::retry_at).min();
        let request = match next {
            None => network
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            Some(at) => network.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        let ready = match request {
            Ok((checkout, url)) => ask(&mut owners, checkout, url, first_wait, &mut fetch),
            Err(mpsc::RecvTimeoutError::Timeout) => retry(&mut owners, Instant::now(), &mut fetch),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let Some((image, checkouts)) = ready else {
            continue;
        };
        for checkout in checkouts {
            if updated.send((checkout, Ok(Some(image.clone())))).is_err() {
                return;
            }
        }
    }
}

type Ready = Option<(Arc<Image>, Vec<Checkout<String>>)>;

/// The picture at `url` for `checkout`, downloaded on the first ask only. A
/// checkout of an owner whose download failed joins those waiting for it.
fn ask(
    owners: &mut HashMap<String, Owner>,
    checkout: Checkout<String>,
    url: String,
    first_wait: Duration,
    fetch: impl FnOnce(&str) -> Option<Arc<Image>>,
) -> Ready {
    match owners.entry(url) {
        Entry::Occupied(mut entry) => match entry.get_mut() {
            Owner::Ready(image) => Some((image.clone(), vec![checkout])),
            Owner::Failed { waiting, .. } => {
                if !waiting.contains(&checkout) {
                    waiting.push(checkout);
                }
                None
            }
        },
        Entry::Vacant(entry) => {
            if let Some(image) = fetch(entry.key()) {
                entry.insert(Owner::Ready(image.clone()));
                return Some((image, vec![checkout]));
            }
            entry.insert(Owner::Failed {
                waiting: vec![checkout],
                wait: first_wait,
                retry_at: Instant::now() + first_wait,
            });
            None
        }
    }
}

/// Tries one owner due at `now` again. Only one, so new requests are served
/// between slow failures.
fn retry(
    owners: &mut HashMap<String, Owner>,
    now: Instant,
    fetch: impl FnOnce(&str) -> Option<Arc<Image>>,
) -> Ready {
    let (url, owner) = owners
        .iter_mut()
        .filter(|(_, owner)| owner.retry_at().is_some_and(|at| at <= now))
        .min_by_key(|(_, owner)| owner.retry_at())?;
    let Owner::Failed {
        waiting,
        wait,
        retry_at,
    } = owner
    else {
        return None;
    };
    let Some(image) = fetch(url) else {
        *wait = (*wait * 2).min(MAX_WAIT);
        // From now, not the due time: a failure may itself take seconds.
        *retry_at = now.max(Instant::now()) + *wait;
        return None;
    };
    let waiting = std::mem::take(waiting);
    *owner = Owner::Ready(image.clone());
    Some((image, waiting))
}

impl Owner {
    fn retry_at(&self) -> Option<Instant> {
        match self {
            Self::Ready(_) => None,
            Self::Failed { retry_at, .. } => Some(*retry_at),
        }
    }
}

#[cfg(test)]
mod tests;
