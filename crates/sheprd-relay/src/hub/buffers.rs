//! The budget for what QUIC peers may have the relay hold (`max_buffer`),
//! and each caller's share of it.

use super::{Buffer, Hub};
use crate::{
    bucket::source_key,
    guard::{exempt, wide_key},
    hub::tally::Counts,
};
use std::{net::IpAddr, sync::Arc};

/// One public address may hold this share of `max_buffer`, and its wide
/// block twice that, so one caller cannot spend everyone's.
const SHARE: u64 = 16;
/// How much of any budget a session that only wants to go faster may fill:
/// one part in this many. The rest is left for connections and sessions
/// still to come.
const SPARE: u64 = 2;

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
        self.reserve_within(address, bytes, self.limits.max_buffer)
    }

    /// The same, but only while the budget and the caller's shares of it
    /// stay half free, so speed never costs anyone a session.
    pub fn reserve_spare(self: &Arc<Self>, address: IpAddr, bytes: u64) -> Option<Buffer> {
        self.reserve_within(address, bytes, self.limits.max_buffer / SPARE)
    }

    fn reserve_within(self: &Arc<Self>, address: IpAddr, bytes: u64, max: u64) -> Option<Buffer> {
        let counted = (!exempt(address)).then_some(address);
        let amount = usize::try_from(bytes).ok()?;
        let mut state = self.state();
        let buffer = &mut state.buffer;
        if buffer.total.saturating_add(bytes) > max {
            return None;
        }
        if let Some(address) = counted {
            let (source, block) = (source_key(address), wide_key(address));
            let share = usize::try_from(max / SHARE).unwrap_or(usize::MAX);
            if buffer.sources.get(&source).saturating_add(amount) > share
                || buffer.blocks.get(&block).saturating_add(amount) > share.saturating_mul(2)
            {
                return None;
            }
            buffer.sources.add_by(source, amount);
            buffer.blocks.add_by(block, amount);
        }
        buffer.total += bytes;
        drop(state);
        Some(Buffer::new(Arc::clone(self), counted, bytes))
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
