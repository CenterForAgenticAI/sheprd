//! What an endpoint remembers about the Tailscale check it is waiting on.
//!
//! A check belongs to the connection that printed it, and every retry replaces
//! that connection and the `live` state that came with it. The typed failure
//! never fills on the transport path at all, so a surface reading `live` alone
//! would show the address for one frame and then nothing. What is worth keeping
//! is the check itself, in one place every surface reads the same way.

use super::LiveState;
use crate::tailscale;
use sheprd_client::TailscaleCheck;

/// A pending check, and the address the user says they have answered.
#[derive(Default)]
pub(super) struct PendingCheck {
    pending: Option<TailscaleCheck>,
    /// The address the user reported answering. The connection that asked is
    /// gone, but its sentence can still be the last thing the endpoint said, and
    /// a retry reads that sentence back: offering a spent address again is what
    /// leaves the prompt up with nothing in it that closes it.
    answered: Option<TailscaleCheck>,
}

impl PendingCheck {
    /// Remember what the last attempt said, in its failure or in the sentence
    /// it left. An attempt that has said nothing yet leaves what is remembered
    /// alone — a retry empties the live error while the check is still pending —
    /// but an attempt that answers with anything else ends the check: the window
    /// must show what the host says now, not an address that no longer applies.
    pub(super) fn observe(&mut self, live: &LiveState, outage: Option<&str>) {
        let sentence = live.error.as_deref().or(outage);
        if let Some(found) = tailscale::check(live.ssh_failure.as_ref(), sentence) {
            self.pending = Some(found);
        } else if live.ssh_failure.is_some() || live.error.is_some() {
            self.pending = None;
        }
    }

    /// The pending check: from the live failure while the transport carries it,
    /// from what this endpoint remembered otherwise. An address the user has
    /// answered is not pending, wherever it is read from. A connection that came
    /// up clears what was remembered (see [`super::Endpoint::poll`]), so this
    /// never answers for a host the window is already showing.
    pub(super) fn pending<'a>(&'a self, live: &'a LiveState) -> Option<&'a TailscaleCheck> {
        let found = tailscale::pending(live.ssh_failure.as_ref()).or(self.pending.as_ref())?;
        (self.answered.as_ref() != Some(found)).then_some(found)
    }

    /// The user says the pending check is answered. Its address belongs to the
    /// connection that printed it, which is gone, so it is not offered again for
    /// as long as that is the answer the endpoint still holds.
    pub(super) fn retire(&mut self, live: &LiveState) {
        self.answered = tailscale::pending(live.ssh_failure.as_ref())
            .or(self.pending.as_ref())
            .cloned();
        self.pending = None;
    }

    /// The host is no longer waiting on a check, or the connection it belonged
    /// to is gone: an address answered before is worth offering again only once
    /// a new one is asked for.
    pub(super) fn clear(&mut self) {
        self.pending = None;
        self.answered = None;
    }
}

#[cfg(test)]
mod tests;
