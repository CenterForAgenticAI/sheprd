//! What to do about one computer, from what it answered and what the app
//! wrote down of it.

use super::State;
use serde::{Deserialize, Serialize};
use sheprd_client::link::ops::{
    Approval, CommitKeyHeld, CommitKeyMode, CommitKeyOffer, CommitKeyStanding, Protection,
};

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
    /// The choice it last said it follows; `None` when it never told one, or
    /// is too old to.
    pub(super) mode: Option<CommitKeyMode>,
}

impl Entry {
    /// Whether the private key is there, or may be.
    pub(super) fn kept(&self) -> bool {
        self.unsure || self.protection.is_some()
    }

    /// Whether it may still sign without the person, who chose `ours`.
    pub(super) fn unasked(&self, ours: CommitKeyMode) -> bool {
        let there = self.mode.unwrap_or_default().approval;
        self.kept()
            && match ours.approval {
                Approval::AtOnce => false,
                Approval::Ask => there == Approval::AtOnce,
                // It is to have no key at all.
                Approval::Phone => true,
            }
    }

    /// Whether the choice `there`, on another computer, is one to follow
    /// everywhere. Anything on that computer can change it, so it may make
    /// the others ask, never stop them; and only when it is news, or what the
    /// person chose here since would never reach it. That a phone signs takes
    /// the key from every computer, which none of them may ask for.
    pub(super) fn tightens(&self, ours: CommitKeyMode, there: CommitKeyMode) -> bool {
        (ours.approval, there.approval) == (Approval::AtOnce, Approval::Ask)
            && there.updated_ms > ours.updated_ms
            && self.mode.is_none_or(|before| before != there)
    }
}

/// `ours`, dated to stand over the choice `there`. Over a less strict one,
/// the same time will do: a phone that made that choice, and has yet to
/// reach this computer, then still knows it for its own.
fn over(ours: CommitKeyMode, there: CommitKeyMode) -> CommitKeyMode {
    let past = if ours.approval > there.approval {
        there.updated_ms
    } else {
        there.updated_ms.saturating_add(1)
    };
    CommitKeyMode {
        updated_ms: ours.updated_ms.max(past),
        ..ours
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
    let public = there.and_then(|held| held.key.public());
    let at = there.map_or(0, |held| held.updated_ms);
    let known = |public: &str| {
        ours.key.public() == Some(public) || entry.sent.iter().any(|sent| sent == public)
    };
    let mine = public.is_some_and(known);
    entry.unsure = false;
    entry.protection = there
        .filter(|_| mine)
        .and_then(|held| held.key.protection());
    entry.sent = public
        .filter(|_| mine)
        .map(str::to_owned)
        .into_iter()
        .collect();
    let followed = there.map(|held| held.mode).unwrap_or_default();
    entry.mode = standing.confirms.then_some(followed);

    let phone = if standing.phones {
        State::Phone
    } else {
        State::Phoneless
    };
    let on_phone = ours.mode.approval == Approval::Phone;
    // The person's phone told that computer first: this one hears of it from
    // them too, and loosens nothing there meanwhile, unless the person acts
    // on it here. A key it still has, as when deleting it failed, is to go,
    // which the choice alone has it do: dated as that key, the offer takes
    // no later one, made there since the person chose otherwise.
    if !on_phone
        && force.is_none()
        && followed.approval == Approval::Phone
        && followed.updated_ms > ours.mode.updated_ms
    {
        return match public {
            None => Next::Stay(phone),
            Some(_) => Next::Offer {
                offer: CommitKeyOffer {
                    updated_ms: at,
                    public: None,
                    seed: None,
                    mode: Some(followed),
                },
                private: false,
            },
        };
    }

    let want = ours.key.public().filter(|_| !entry.excluded && !on_phone);
    let later = at > ours.updated_ms;
    // One that cannot ask the person would sign without them.
    let asks = standing.confirms || ours.mode.approval == Approval::AtOnce;
    let private = want.is_some() && standing.can.is_some() && entry.allowed && asks;
    let mode = standing.confirms.then(|| over(ours.mode, followed));
    match (want, public) {
        (None, None) if on_phone && mode.is_none() => return Next::Stay(State::Old),
        (None, None) if mode.is_none() || followed.approval == ours.mode.approval => {
            return Next::Stay(if on_phone { phone } else { State::Removed });
        }
        // Without a key too, it has to know who signs.
        (None, None) => {
            return Next::Offer {
                offer: CommitKeyOffer {
                    updated_ms: at,
                    public: None,
                    seed: None,
                    mode,
                },
                private: false,
            };
        }
        (None, Some(_)) => {
            let earlier = !entry.excluded && !later;
            if !(mine || earlier || on_phone || force == Some(Force::Remove)) {
                return Next::Stay(State::Other);
            }
        }
        (Some(want), Some(public)) if want == public => {
            let current = mode.is_none() || followed.approval == ours.mode.approval;
            if entry.protection.is_some() && asks {
                if current {
                    return Next::Stay(State::Holds);
                }
                // The key stays as it is; only the mode is news.
                return Next::Offer {
                    offer: CommitKeyOffer {
                        updated_ms: at,
                        public: Some(want.to_owned()),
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
        if !entry.sent.iter().any(|sent| sent == want) {
            entry.sent.push(want.to_owned());
        }
    }
    Next::Offer {
        offer: CommitKeyOffer {
            // Past what it holds, whichever clock that came from.
            updated_ms: ours.updated_ms.max(at.saturating_add(1)),
            public: want.map(str::to_owned),
            seed: None,
            mode,
        },
        private,
    }
}
