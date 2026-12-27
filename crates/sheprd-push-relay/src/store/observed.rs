//! A store whose operations are timed and counted for the metrics.

use super::{Result, Revoked, Store};
use crate::{
    credential::DeviceId,
    metrics::{Metrics, Operation},
};
use std::sync::Arc;

/// `S`, with each operation counted in the relay's metrics.
#[derive(Clone, Debug)]
pub struct Observed<S> {
    metrics: Arc<Metrics>,
    store: S,
}

impl<S> Observed<S> {
    #[must_use]
    pub fn new(store: S, metrics: Arc<Metrics>) -> Self {
        Self { metrics, store }
    }
}

impl<S: Store> Store for Observed<S> {
    async fn revoke(&self, what: &Revoked, until_s: u64) -> Result<()> {
        let work = self.store.revoke(what, until_s);
        self.metrics.signals.stored(Operation::Revoke, work).await
    }

    async fn is_revoked(&self, device: DeviceId, handle: &str) -> Result<bool> {
        let work = self.store.is_revoked(device, handle);
        self.metrics.signals.stored(Operation::Check, work).await
    }

    async fn purge(&self, now_s: u64) -> Result<usize> {
        let work = self.store.purge(now_s);
        self.metrics.signals.stored(Operation::Purge, work).await
    }
}
