//! Where the fleet's computers take webhooks, as this daemon keeps it
//! (`control::fleet::hook_labels` for what travels): its own names, the
//! newest each member signed, and when each was last seen to go. Kept in
//! `fleet/hooks.json`, so a computer that is off is still named after a
//! restart. A member's leave with it.

use super::{Fleet, store};
use crate::control::fleet::{
    FleetId, Kind, MemberId,
    hook_labels::{Computer, Computers, Labels, MAX_HOSTS, Signed},
    sync,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::watch;

/// How often this computer's own address is looked at: the certificate
/// that settles it comes on its own time.
const LOOK: Duration = Duration::from_secs(15);

#[derive(Debug)]
struct Held {
    signed: Signed,
    labels: Labels,
}

#[derive(Debug, Default)]
struct Kept {
    /// This computer's names, the one in use first.
    own: Vec<String>,
    /// The fleet `held` was signed for.
    fleet: Option<FleetId>,
    held: BTreeMap<MemberId, Held>,
    /// When each member that is away was seen to go, in Unix milliseconds.
    away: BTreeMap<MemberId, u64>,
    /// The members connected when last looked at; not saved.
    online: BTreeSet<MemberId>,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    own: Vec<String>,
    #[serde(default)]
    fleet: Option<String>,
    #[serde(default)]
    held: Vec<HeldFile>,
    #[serde(default)]
    away: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
struct HeldFile {
    payload: String,
    signature: String,
}

/// What the daemon keeps of every computer's names.
#[derive(Debug)]
pub(crate) struct HookLabels {
    kept: Mutex<Kept>,
    /// Bumped when a name moves, so open sessions pass it on.
    changed: watch::Sender<u64>,
}

impl HookLabels {
    /// Reads what `state_dir` keeps. A file that does not read starts
    /// afresh: the members send theirs again. Blocking.
    pub(super) fn load(state_dir: &Path) -> Self {
        Self {
            kept: Mutex::new(read(state_dir)),
            changed: watch::Sender::new(0),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn watch(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    fn bump(&self) {
        self.changed
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// The records of `serving` the other side was not `told` yet, which
    /// it then was.
    pub(super) fn untold(
        &self,
        serving: FleetId,
        told: &mut BTreeMap<MemberId, u64>,
    ) -> Vec<Signed> {
        let kept = self.kept();
        if kept.fleet != Some(serving) {
            return Vec::new();
        }
        let mut records = Vec::new();
        for (member, held) in &kept.held {
            if told.get(member).is_none_or(|at| *at < held.labels.at) {
                told.insert(*member, held.labels.at);
                records.push(held.signed.clone());
            }
        }
        records
    }
}

impl Fleet {
    /// Brings what is kept in step with the fleet as it is now: `host`,
    /// the name this computer takes webhooks at, signed when it moved;
    /// the records of members that left, or of another fleet, dropped; and
    /// who came and went. Blocking.
    pub(crate) fn refresh_hook_labels(&self, host: Option<&str>, now_ms: u64) {
        let computers = self.computers();
        let online: BTreeSet<MemberId> = self.peers.online(self.me()).into_iter().collect();
        let attached = self.peers.attached();
        let mut kept = self.hook_labels.kept();
        let mut dirty = false;
        let mut moved = false;
        if let Some(host) = host.filter(|host| crate::hooks::valid_host(host))
            && kept.own.first().map(String::as_str) != Some(host)
        {
            kept.own.retain(|known| known != host);
            kept.own.insert(0, host.to_owned());
            kept.own.truncate(MAX_HOSTS);
            dirty = true;
        }
        let fleet = computers.as_ref().map(|(fleet, _)| *fleet);
        if kept.fleet != fleet {
            kept.fleet = fleet;
            kept.held.clear();
            kept.away.clear();
            kept.online.clear();
            dirty = true;
        }
        if let Some((fleet, members)) = &computers {
            let before = kept.held.len() + kept.away.len();
            kept.held.retain(|member, _| members.contains_key(member));
            kept.away.retain(|member, _| members.contains_key(member));
            dirty |= before != kept.held.len() + kept.away.len();
            let mine = kept.held.get(&self.me()).map(|held| &held.labels);
            if mine.is_none_or(|mine| mine.hosts != kept.own) {
                let labels = Labels {
                    member: self.me(),
                    at: mine.map_or(now_ms, |mine| now_ms.max(mine.at.saturating_add(1))),
                    hosts: kept.own.clone(),
                };
                match Signed::new(*fleet, &labels, self.key()) {
                    Ok(signed) => {
                        kept.held.insert(self.me(), Held { signed, labels });
                        dirty = true;
                        moved = true;
                    }
                    Err(error) => tracing::warn!(%error, "could not sign the webhooks address"),
                }
            }
            // Cut off from the tree, this computer knows nothing new of
            // the others.
            if attached {
                for member in online.iter().filter(|member| members.contains_key(member)) {
                    dirty |= kept.away.remove(member).is_some();
                }
                let gone: Vec<MemberId> = kept.online.difference(&online).copied().collect();
                for member in gone.iter().filter(|member| members.contains_key(member)) {
                    kept.away.insert(*member, now_ms);
                    dirty = true;
                }
                kept.online = online;
            }
        }
        if dirty {
            save(self.state_dir(), &kept);
        }
        drop(kept);
        if moved {
            self.hook_labels.bump();
        }
    }

    /// Keeps the records another member passed on into the fleet
    /// `serving`: each that a live computer of it signed and that is newer
    /// than what is held. Others are dropped, and never end the session.
    /// Returns those that count as told to whoever sent them. Blocking.
    pub(crate) fn take_hook_labels(
        &self,
        serving: FleetId,
        records: Vec<Signed>,
        now_ms: u64,
    ) -> Vec<(MemberId, u64)> {
        let checked: Vec<Held> = {
            let inner = self.inner();
            let Some(log) = inner.log.as_ref().filter(|log| log.fleet() == serving) else {
                return Vec::new();
            };
            records
                .into_iter()
                .filter_map(|signed| {
                    let labels = signed
                        .verify(log, now_ms)
                        .inspect_err(
                            |error| tracing::debug!(%error, "a member's webhooks address was refused"),
                        )
                        .ok()?;
                    let computer = log.state().members.get(&labels.member)?;
                    (computer.bundle.kind == Kind::Computer).then_some(Held { signed, labels })
                })
                .collect()
        };
        let told = checked
            .iter()
            .map(|held| (held.labels.member, held.labels.at))
            .collect();
        let mut kept = self.hook_labels.kept();
        if kept.fleet != Some(serving) {
            return Vec::new();
        }
        let mut moved = false;
        for held in checked {
            let member = held.labels.member;
            if kept
                .held
                .get(&member)
                .is_some_and(|known| known.labels.at >= held.labels.at)
            {
                continue;
            }
            if member == self.me() {
                // Signed here before this computer lost its file: names
                // it had, which the next refresh signs with today's.
                for host in &held.labels.hosts {
                    if !kept.own.contains(host) && kept.own.len() < MAX_HOSTS {
                        kept.own.push(host.clone());
                    }
                }
            }
            kept.held.insert(member, held);
            moved = true;
        }
        if moved {
            save(self.state_dir(), &kept);
        }
        drop(kept);
        if moved {
            self.hook_labels.bump();
        }
        told
    }

    /// This computer's names, and each other computer's with its name.
    pub(crate) fn hook_computers(&self) -> Computers {
        let suspended = self.suspended();
        let computers = self.computers();
        let online = self.peers.online(self.me());
        let kept = self.hook_labels.kept();
        let others = computers
            .into_iter()
            .flat_map(|(_, members)| members)
            .filter(|(id, _)| *id != self.me() && !suspended.contains(id))
            .map(|(id, name)| {
                let connected = online.contains(&id);
                Computer {
                    id: id.to_string(),
                    name,
                    hosts: kept.held.get(&id).map(|held| held.labels.hosts.clone()),
                    connected,
                    offline_since_ms: kept.away.get(&id).copied().filter(|_| !connected),
                }
            })
            .collect();
        Computers {
            own: kept.own.clone(),
            others,
        }
    }

    /// The fleet and its live computers' names, while this computer is one.
    fn computers(&self) -> Option<(FleetId, BTreeMap<MemberId, String>)> {
        let inner = self.inner();
        let log = inner.log.as_ref().filter(|log| log.is_member(&self.me()))?;
        let members = log
            .state()
            .members
            .iter()
            .filter(|(_, member)| member.bundle.kind == Kind::Computer)
            .map(|(id, member)| (*id, member.bundle.name.clone()))
            .collect();
        Some((log.fleet(), members))
    }
}

/// The name this computer takes webhooks at now, once a relay gave one.
pub(crate) fn host(state: &crate::web::State) -> Option<String> {
    use crate::control::WebShareState;
    let url = match state.relay.as_ref()?.web_share()?.hooks_status()? {
        WebShareState::Ready { url, .. } | WebShareState::Issuing { url } => url,
        WebShareState::Failed { url, .. } => url?,
        WebShareState::Waiting | WebShareState::NoZone { .. } => return None,
    };
    let host = url
        .strip_prefix("https://")?
        .strip_suffix(crate::hooks::PATH_PREFIX)?;
    Some(host.to_ascii_lowercase())
}

/// Keeps the names current for the life of the daemon.
pub(crate) async fn run(state: crate::web::Shared, fleet: Arc<Fleet>) {
    let mut changed = fleet.watch();
    let mut roster = fleet.peers.roster_changes();
    let mut look = tokio::time::interval(LOOK);
    loop {
        tokio::select! {
            result = changed.changed() => if result.is_err() { return },
            result = roster.changed() => if result.is_err() { return },
            _ = look.tick() => {}
        }
        let (state, fleet) = (state.clone(), fleet.clone());
        let _ = tokio::task::spawn_blocking(move || {
            fleet.refresh_hook_labels(host(&state).as_deref(), crate::web::now_ms());
        })
        .await;
    }
}

/// Forgets the members' names in `state_dir`, for a scrub with no daemon;
/// this computer's stay. Blocking.
pub(super) fn forget_members(state_dir: &Path) {
    let own = read(state_dir).own;
    if !own.is_empty() {
        save(
            state_dir,
            &Kept {
                own,
                ..Kept::default()
            },
        );
    } else if let Err(error) = store::remove_hook_labels(state_dir) {
        tracing::warn!(%error, "could not remove the fleet's webhook addresses");
    }
}

fn read(state_dir: &Path) -> Kept {
    let file = match store::load_hook_labels(state_dir) {
        Ok(Some(bytes)) => serde_json::from_slice::<File>(&bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "the fleet's webhook addresses did not read; starting afresh");
            File::default()
        }),
        Ok(None) => File::default(),
        Err(error) => {
            tracing::warn!(%error, "the fleet's webhook addresses did not read; starting afresh");
            File::default()
        }
    };
    Kept {
        own: file
            .own
            .into_iter()
            .filter(|host| crate::hooks::valid_host(host))
            .take(MAX_HOSTS)
            .collect(),
        fleet: file.fleet.as_deref().and_then(FleetId::from_hex),
        held: file
            .held
            .iter()
            .filter_map(|one| {
                let signed = Signed {
                    payload: sync::bytes(&one.payload).ok()?,
                    signature: sync::bytes(&one.signature).ok()?.try_into().ok()?,
                };
                let labels = signed.read().ok()?;
                Some((labels.member, Held { signed, labels }))
            })
            .collect(),
        away: file
            .away
            .iter()
            .filter_map(|(member, at)| Some((MemberId::from_hex(member)?, *at)))
            .collect(),
        online: BTreeSet::new(),
    }
}

/// Writes `kept`; one that fails is only logged, as members send theirs
/// again and this computer's own is known from its relay.
fn save(state_dir: &Path, kept: &Kept) {
    let file = File {
        own: kept.own.clone(),
        fleet: kept.fleet.map(|fleet| fleet.to_string()),
        held: kept
            .held
            .values()
            .map(|held| HeldFile {
                payload: sync::text(&held.signed.payload),
                signature: sync::text(&held.signed.signature),
            })
            .collect(),
        away: kept
            .away
            .iter()
            .map(|(member, at)| (member.to_string(), *at))
            .collect(),
    };
    let Ok(bytes) = serde_json::to_vec(&file) else {
        return;
    };
    if let Err(error) = store::save_hook_labels(state_dir, &bytes) {
        tracing::warn!(%error, "could not keep the fleet's webhook addresses");
    }
}
