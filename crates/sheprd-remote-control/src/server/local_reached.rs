//! When devices on each local network last connected to the HTTPS port: proof
//! that the firewall lets them in (`app::filtered`).
//!
//! On Linux, where a firewall's rules may be readable by root alone and their
//! files say when they changed, the proof outlives the daemon. Elsewhere it
//! does not: nothing could tell it from rules changed while Sheprd was closed.

use crate::{
    app::{edited, interfaces::Subnet},
    control::LocalReach,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "local-reached.json";
/// The networks remembered, the latest.
const MAX_NETWORKS: usize = 8;
/// How soon the same device is looked at again.
const CHECK_AGAIN: Duration = Duration::from_secs(1);
/// How old the saved time of a network may grow while devices keep connecting.
const SAVE_AGAIN_MS: u64 = 60_000;

/// What is saved: the proof is for one port.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    port: u16,
    networks: Vec<LocalReach>,
}

#[derive(Default)]
struct Seen {
    checked: Option<(IpAddr, Instant)>,
    /// The latest first.
    networks: Vec<LocalReach>,
    saved: Vec<LocalReach>,
}

struct Inner {
    /// Where it is kept, if it is.
    file: Option<PathBuf>,
    port: u16,
    seen: Mutex<Seen>,
}

#[derive(Clone)]
pub(crate) struct LocalReached(Arc<Inner>);

impl LocalReached {
    /// What devices reached on `port` before, as kept in `state_dir`.
    /// Blocking.
    pub(super) fn load(state_dir: &Path, port: u16) -> Self {
        if cfg!(target_os = "linux") {
            Self::kept(state_dir.join(FILE), port)
        } else {
            Self::new(None, port, Vec::new())
        }
    }

    fn kept(file: PathBuf, port: u16) -> Self {
        let saved: Saved = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut networks = saved.networks;
        networks.truncate(MAX_NETWORKS);
        if saved.port != port {
            networks.clear();
        }
        Self::new(Some(file), port, networks)
    }

    fn new(file: Option<PathBuf>, port: u16, networks: Vec<LocalReach>) -> Self {
        Self(Arc::new(Inner {
            file,
            port,
            seen: Mutex::new(Seen {
                checked: None,
                saved: networks.clone(),
                networks,
            }),
        }))
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self::new(None, 0, Vec::new())
    }

    /// Notes a connection from `peer`. Never blocks the caller: finding its
    /// network reads this computer's interfaces, on a blocking thread.
    pub(super) fn note(&self, peer: IpAddr) {
        if !self.due(peer, Instant::now()) {
            return;
        }
        let reached = self.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(subnet) = crate::app::interfaces::local_network(peer) {
                reached.record(subnet, SystemTime::now());
            }
        });
    }

    /// Whether `peer` may be on a local network and was not just looked at.
    fn due(&self, peer: IpAddr, now: Instant) -> bool {
        if !matches!(peer.to_canonical(), IpAddr::V4(peer) if peer.is_private()) {
            return false;
        }
        let checked = &mut self.seen().checked;
        if checked.is_some_and(|(last, at)| {
            last == peer && now.saturating_duration_since(at) < CHECK_AGAIN
        }) {
            return false;
        }
        *checked = Some((peer, now));
        true
    }

    /// Blocking: it may write the file, one writer at a time.
    fn record(&self, subnet: Subnet, at: SystemTime) {
        let at_ms = at.duration_since(UNIX_EPOCH).map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
        {
            let mut seen = self.seen();
            seen.networks.retain(|reach| reach.subnet != subnet);
            seen.networks.insert(0, LocalReach { at_ms, subnet });
            seen.networks.truncate(MAX_NETWORKS);
            let recent = seen.saved.iter().any(|saved| {
                saved.subnet == subnet && at_ms.saturating_sub(saved.at_ms) < SAVE_AGAIN_MS
            });
            if recent {
                return;
            }
        }
        let Some(file) = &self.0.file else {
            return;
        };
        let saved = edited::locked(file, || {
            // Read here, so the last to write has the latest.
            let networks = self.networks();
            self.seen().saved = networks.clone();
            let port = self.0.port;
            edited::save(file, &Saved { port, networks })
        });
        if let Err(error) = saved {
            tracing::warn!(%error, "Cannot keep which local networks reach remote control");
        }
    }

    /// When a device last connected from each network, the latest first.
    pub(super) fn networks(&self) -> Vec<LocalReach> {
        self.seen().networks.clone()
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.0.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
