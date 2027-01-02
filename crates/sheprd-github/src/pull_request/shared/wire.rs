//! The coordinator sees opaque lookup IDs, short leases and sealed answers.
//! Only a reader holding the same credential can open a result. Peers cannot
//! submit GraphQL or cause the coordinator to use its own credentials.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

pub const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_SLOTS: usize = 512;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const LEASE: Duration = Duration::from_secs(30);
pub type Id = [u8; 32];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exchange {
    pub ticket: [u8; 16],
    pub account: Id,
    pub action: Action,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Acquire {
        keys: Vec<Id>,
        since: i64,
    },
    Finish {
        results: Vec<(Id, Option<Sealed>)>,
        pause: Option<Sealed>,
    },
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Sealed {
    pub at: i64,
    pub data: String,
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealed")
            .field("at", &self.at)
            .field("bytes", &self.data.len())
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Read {
        slots: Vec<Decision>,
        pause: Option<Sealed>,
    },
    Done,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Decision {
    Fetch,
    Wait,
    Hit(Sealed),
}

impl Exchange {
    pub fn valid(&self) -> bool {
        match &self.action {
            Action::Acquire { keys, .. } => {
                (1..=super::super::batch::BATCH_LIMIT).contains(&keys.len())
            }
            Action::Finish { results, pause } => {
                (1..=super::super::batch::BATCH_LIMIT).contains(&results.len())
                    && pause.as_ref().is_none_or(|p| p.data.len() <= 2048)
                    && results
                        .iter()
                        .filter_map(|(_, s)| s.as_ref())
                        .map(|s| s.data.len())
                        .sum::<usize>()
                        <= MAX_FRAME / 2
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct Board {
    slots: BTreeMap<Id, Slot>,
    pauses: BTreeMap<Id, Sealed>,
}

#[derive(Debug)]
struct Slot {
    touched: Instant,
    claim: Option<([u8; 16], Id, Id)>,
    answer: Option<Sealed>,
}

impl Slot {
    fn bytes(&self) -> usize {
        self.answer.as_ref().map_or(0, |s| s.data.len())
    }
}

impl Board {
    /// Runs under the coordinator's lock. Never waits for a reader or a peer.
    pub fn exchange(&mut self, member: Id, request: Exchange, now: Instant, wall_ms: i64) -> Reply {
        if !request.valid() {
            return Reply::Unavailable;
        }
        let Exchange {
            ticket,
            account,
            action,
        } = request;
        let claim = Some((ticket, member, account));
        self.pauses.retain(|_, p| p.at > wall_ms);
        self.slots.retain(|_, slot| {
            if now.saturating_duration_since(slot.touched) >= LEASE {
                slot.claim = None;
            }
            slot.claim.is_some()
                || slot
                    .answer
                    .as_ref()
                    .is_some_and(|a| a.at >= wall_ms.saturating_sub(super::RETAIN_MS))
        });
        match action {
            Action::Acquire { keys, since } => {
                let mut room = MAX_FRAME / 2;
                let mut slots = Vec::with_capacity(keys.len());
                for key in keys {
                    if !self.slots.contains_key(&key)
                        && self.slots.len() >= MAX_SLOTS
                        && !self.evict()
                    {
                        slots.push(Decision::Wait);
                        continue;
                    }
                    let slot = self.slots.entry(key).or_insert(Slot {
                        touched: now,
                        claim: None,
                        answer: None,
                    });
                    if let Some(answer) = &slot.answer
                        && (answer.at >= since || self.pauses.contains_key(&account))
                        && answer.data.len() <= room
                    {
                        room -= answer.data.len();
                        slots.push(Decision::Hit(answer.clone()));
                    } else if slot.claim.is_some() && slot.claim != claim {
                        slots.push(Decision::Wait);
                    } else {
                        slot.claim = claim;
                        slot.touched = now;
                        slots.push(Decision::Fetch);
                    }
                }
                Reply::Read {
                    slots,
                    pause: self.pauses.get(&account).cloned(),
                }
            }
            Action::Finish { results, pause } => {
                let mut owned = false;
                for (key, answer) in results {
                    let Some(slot) = self.slots.get_mut(&key).filter(|s| s.claim == claim) else {
                        continue;
                    };
                    owned = true;
                    slot.claim = None;
                    if let Some(answer) = answer
                        && answer.at <= wall_ms.saturating_add(300_000)
                        && slot.answer.as_ref().is_none_or(|old| answer.at >= old.at)
                    {
                        slot.answer = Some(answer);
                    }
                }
                if owned
                    && let Some(pause) = pause
                    && pause.at > wall_ms
                    && pause.at <= wall_ms.saturating_add(86_400_000)
                    && self
                        .pauses
                        .get(&account)
                        .is_none_or(|old| old.at < pause.at)
                    && (self.pauses.len() < MAX_SLOTS || self.pauses.contains_key(&account))
                {
                    self.pauses.insert(account, pause);
                }
                while self.slots.values().map(Slot::bytes).sum::<usize>() > MAX_BYTES
                    && self.evict()
                {}
                Reply::Done
            }
        }
    }

    fn evict(&mut self) -> bool {
        let Some(key) = self
            .slots
            .iter()
            .filter(|(_, s)| s.claim.is_none())
            .min_by_key(|(_, s)| s.touched)
            .map(|(k, _)| *k)
        else {
            return false;
        };
        self.slots.remove(&key);
        true
    }
}
