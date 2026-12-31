//! What to do about one computer, from what it answered and what the app
//! wrote down of it.

use super::State;
use serde::{Deserialize, Serialize};
use sheprd_client::link::ops::{CommitKeyHeld, CommitKeyOffer, CommitKeyStanding, Protection};

/// What this app knows of the key on one computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Entry {
    pub(super) name: String,
    /// The public halves of the keys this app sent it that it may hold.
    pub(super) sent: Vec<String>,
    /// What protects the private key there, once it answered.
    pub(super) protection: Option<Protection>,
    /// The private key was sent, with no answer yet.
    pub(super) unsure: bool,
    /// The person removed the key there: none is sent.
    pub(super) excluded: bool,
    /// The person had this key copied there: it was in the fleet when they
    /// made the key, or they pressed the button. Any member of the fleet can
    /// add a host, so one that joins later waits for the person. A new key
    /// starts over.
    pub(super) allowed: bool,
}

impl Entry {
    /// Whether the private key is there, or may be.
    pub(super) fn kept(&self) -> bool {
        self.unsure || self.protection.is_some()
    }
}

/// What a button asked of one computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Force {
    Copy,
    Remove,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Stay(State),
    /// To send, with the private key added when `private`.
    Offer {
        offer: CommitKeyOffer,
        private: bool,
    },
}

/// Updates `entry` from `standing`, and for the offer that is due if any.
pub(super) fn next(
    ours: &CommitKeyHeld,
    entry: &mut Entry,
    force: Option<Force>,
    standing: &CommitKeyStanding,
) -> Next {
    let there = standing.held.as_ref();
    let public = there.and_then(|held| held.public.as_ref());
    let at = there.map_or(0, |held| held.updated_ms);
    let known =
        |public: &String| ours.public.as_ref() == Some(public) || entry.sent.contains(public);
    let mine = public.is_some_and(known);
    entry.unsure = false;
    entry.protection = there.filter(|_| mine).and_then(|held| held.protection);
    entry.sent = public.filter(|_| mine).cloned().into_iter().collect();

    let want = ours.public.as_ref().filter(|_| !entry.excluded);
    let later = at > ours.updated_ms;
    // One that cannot ask the person would sign without them.
    let asks = standing.confirms || !ours.mode.confirm;
    let private = want.is_some() && standing.can.is_some() && entry.allowed && asks;
    let mode = standing.confirms.then_some(ours.mode);
    match (want, public) {
        (None, None) => return Next::Stay(State::Removed),
        (None, Some(_)) => {
            let earlier = !entry.excluded && !later;
            if !(mine || earlier || force == Some(Force::Remove)) {
                return Next::Stay(State::Other);
            }
        }
        (Some(want), Some(public)) if want == public => {
            let current = mode.is_none() || there.is_some_and(|held| held.mode == ours.mode);
            if entry.protection.is_some() && asks {
                if current {
                    return Next::Stay(State::Holds);
                }
                // The key stays as it is; only the mode is news.
                return Next::Offer {
                    offer: CommitKeyOffer {
                        updated_ms: at,
                        public: Some(want.clone()),
                        seed: None,
                        mode,
                    },
                    private: false,
                };
            }
            if !asks && entry.protection.is_none() {
                return Next::Stay(State::Old);
            }
            if standing.can.is_none() {
                return Next::Stay(State::Unprotected);
            }
            if !entry.allowed {
                return Next::Stay(State::New);
            }
        }
        (Some(_), _) if mine || !later || force == Some(Force::Copy) => {}
        (Some(_), Some(_)) => return Next::Stay(State::Other),
        // Another computer removed it since.
        (Some(_), None) => return Next::Stay(State::Removed),
    }
    if private && let Some(want) = want {
        entry.unsure = true;
        if !entry.sent.contains(want) {
            entry.sent.push(want.clone());
        }
    }
    Next::Offer {
        offer: CommitKeyOffer {
            // Past what it holds, whichever clock that came from.
            updated_ms: ours.updated_ms.max(at.saturating_add(1)),
            public: want.cloned(),
            seed: None,
            mode,
        },
        private,
    }
}
