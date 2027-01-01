//! The budget for what QUIC peers may have the relay hold (`max_buffer`),
//! and each caller's share of it.

use crate::{
    bucket::source_key,
    guard::{exempt, wide_key},
    hub::{Buffer, Hub, tally::Counts},
    metrics::BufferLimit,
};
use std::{net::IpAddr, sync::Arc};

#[derive(Clone, Copy)]
enum Budget {
    Full,
    Spare,
}

/// Bytes of window granted, in all and per caller.
#[derive(Debug, Default)]
pub(super) struct Buffered {
    blocks: Counts<IpAddr>,
    sources: Counts<IpAddr>,
    pub(super) total: u64,
}

impl Buffered {
    /// Bytes granted to `address`; none are counted for a private one.
    pub(super) fn held(&self, address: IpAddr) -> usize {
        self.sources.get(&source_key(address))
    }
}

impl Hub {
    /// Takes `bytes` from the budget for what QUIC peers may have the relay
    /// hold for `address`, or `None` when that would pass `max_buffer`, or
    /// that address's or block's share of it. A private address, which
    /// only a relay on a private network sees, has only the total.
    pub fn reserve_buffer(self: &Arc<Self>, address: IpAddr, bytes: u64) -> Option<Buffer> {
        self.reserve_within(address, bytes, Budget::Full)
            .inspect_err(|limit| self.metrics.signals.buffer_refused(*limit))
            .ok()
    }

    /// A stalled stream may use the full budget. A failed expansion is
    /// backpressure on an existing session, so it never counts as a refusal.
    #[cfg(feature = "quic-server")]
    pub(crate) fn reserve_room(self: &Arc<Self>, address: IpAddr, bytes: u64) -> Option<Buffer> {
        self.reserve_within(address, bytes, Budget::Full).ok()
    }

    /// The same, but only while the budget and the caller's shares of it
    /// stay half free, so speed never costs anyone a session.
    pub fn reserve_spare(self: &Arc<Self>, address: IpAddr, bytes: u64) -> Option<Buffer> {
        self.reserve_within(address, bytes, Budget::Spare).ok()
    }

    fn reserve_within(
        self: &Arc<Self>,
        address: IpAddr,
        bytes: u64,
        budget: Budget,
    ) -> Result<Buffer, BufferLimit> {
        let cap = |bytes: u64| match budget {
            Budget::Full => bytes,
            Budget::Spare => bytes / 2,
        };
        let counted = (!exempt(address)).then_some(address);
        let amount = usize::try_from(bytes).map_err(|_| BufferLimit::Total)?;
        let mut state = self.state();
        let buffer = &mut state.buffer;
        if bytes > cap(self.limits.max_buffer).saturating_sub(buffer.total) {
            return Err(BufferLimit::Total);
        }
        if let Some(address) = counted {
            let (source, block) = (source_key(address), wide_key(address));
            let remaining = |limit, held| {
                usize::try_from(cap(limit))
                    .unwrap_or(usize::MAX)
                    .saturating_sub(held)
            };
            if amount > remaining(self.limits.buffer_per_ip(), buffer.sources.get(&source)) {
                return Err(BufferLimit::Address);
            }
            if amount > remaining(self.limits.buffer_per_block(), buffer.blocks.get(&block)) {
                return Err(BufferLimit::Block);
            }
            buffer.sources.add_by(source, amount);
            buffer.blocks.add_by(block, amount);
        }
        buffer.total += bytes;
        drop(state);
        Ok(Buffer::new(Arc::clone(self), counted, bytes))
    }

    /// Gives back what [`Hub::reserve_buffer`] took.
    pub(super) fn release_buffer(&self, counted: Option<IpAddr>, bytes: u64) {
        let mut state = self.state();
        let buffer = &mut state.buffer;
        buffer.total = buffer.total.saturating_sub(bytes);
        if let (Some(address), Ok(amount)) = (counted, usize::try_from(bytes)) {
            buffer.sources.remove_by(&source_key(address), amount);
            buffer.blocks.remove_by(&wide_key(address), amount);
        }
    }
}
