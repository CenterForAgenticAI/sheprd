//! Shared sessions' sealed invitations, held for their listeners. The relay
//! cannot open one: it files the bytes under the id the host chose and hands
//! them to whoever asks for that id. Each goes with its listener, and all of
//! them together stay within a fixed budget.

use super::{Hub, State};
use crate::{
    RouteId,
    wire::{InvitationId, MAX_INVITATION},
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// Invitations one listener may hold: a share's links.
pub const MAX_PER_LISTENER: usize = 16;
/// Sealed bytes the relay holds in all.
pub const MAX_BYTES: usize = 4096 * MAX_INVITATION;

#[derive(Debug, Default)]
pub(super) struct Invitations {
    bytes: usize,
    held: HashMap<InvitationId, Held>,
}

#[derive(Debug)]
struct Held {
    expires: Instant,
    generation: u64,
    route: RouteId,
    sealed: Arc<[u8]>,
}

impl Invitations {
    /// Lets go of `route`'s invitations, as its listener stops.
    pub(super) fn remove_route(&mut self, route: &RouteId) {
        self.retain(|held| held.route != *route);
    }

    fn retain(&mut self, mut keep: impl FnMut(&Held) -> bool) {
        let mut freed = 0;
        self.held.retain(|_, held| {
            let kept = keep(held);
            if !kept {
                freed += held.sealed.len();
            }
            kept
        });
        self.bytes -= freed;
    }
}

impl Hub {
    /// Holds `sealed` under `id` for `route`'s listener `generation`, for
    /// `lifetime`. False when that listener is gone, the id is another's,
    /// or a budget is spent.
    pub(super) fn add_invitation(
        &self,
        (route, generation): (RouteId, u64),
        id: InvitationId,
        sealed: Vec<u8>,
        lifetime: Duration,
    ) -> bool {
        let mut state = self.state();
        let State {
            invitations,
            listeners,
            ..
        } = &mut *state;
        if listeners
            .get(&route)
            .is_none_or(|listener| listener.generation != generation)
        {
            return false;
        }
        let now = Instant::now();
        invitations.retain(|held| held.expires > now);
        let mine = |held: &Held| held.route == route && held.generation == generation;
        match invitations.held.get(&id) {
            // The same listener may hold its own id again, as a refresh.
            Some(held) if mine(held) => {
                let old = held.sealed.len();
                invitations.bytes -= old;
                invitations.held.remove(&id);
            }
            Some(_) => return false,
            None => {}
        }
        let count = invitations.held.values().filter(|held| mine(held)).count();
        if count >= MAX_PER_LISTENER || invitations.bytes + sealed.len() > MAX_BYTES {
            return false;
        }
        invitations.bytes += sealed.len();
        invitations.held.insert(
            id,
            Held {
                expires: now + lifetime,
                generation,
                route,
                sealed: sealed.into(),
            },
        );
        true
    }

    /// The sealed bytes held under `id`, while their listener listens and
    /// they have not expired.
    #[must_use]
    pub fn invitation(&self, id: &InvitationId) -> Option<Arc<[u8]>> {
        let state = self.state();
        let held = state.invitations.held.get(id)?;
        let listening = state
            .listeners
            .get(&held.route)
            .is_some_and(|listener| listener.generation == held.generation);
        (listening && held.expires > Instant::now()).then(|| Arc::clone(&held.sealed))
    }
}
