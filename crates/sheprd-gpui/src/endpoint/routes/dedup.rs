//! Deduplicating saved SSH profiles in `endpoints.json` that reach the same
//! physical machine (proven by intersecting trusted SSH host keys) so the
//! sidebar shows one host with all of its routes attached.

use super::MergedProfile;
use sheprd_client::SavedHost;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// How long a target's `known_host_keys` reading stays cached on the catalog
/// loader thread before re-reading `known_hosts`.
const KEY_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_CACHED_TARGETS: usize = 256;

/// Locally resolved SSH identity for one catalog target: its effective SSH
/// user (from `ssh -G`) and trusted SSH host keys (from local `known_hosts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TargetIdentity {
    pub(crate) user: Option<String>,
    pub(crate) keys: Vec<String>,
}

/// One deduplicated host produced from one or more `SavedHost` catalog entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupedHost {
    /// The canonical profile kept as this host's primary `Endpoint`.
    pub(crate) canonical: SavedHost,
    /// Effective SSH login user resolved via `ssh -G`, if known.
    pub(crate) ssh_user: Option<String>,
    /// Union of trusted SSH host keys (`TYPE BASE64`) across the group.
    pub(crate) host_keys: Vec<String>,
    /// Additional saved profiles collapsed into this single host.
    pub(crate) merged: Vec<MergedProfile>,
}

/// Loads (with a short bounded cache) trusted SSH host keys and resolved SSH
/// users for every `hosts` entry and collapses duplicates sharing a session,
/// SSH account, and any trusted host key.
/// Blocking: call only from the background catalog loader thread.
pub(crate) fn group_saved_hosts(hosts: Vec<SavedHost>) -> Vec<GroupedHost> {
    let identities = load_cached_identities(&hosts);
    deduplicate_hosts(hosts, &identities)
}

fn load_cached_identities(hosts: &[SavedHost]) -> HashMap<String, TargetIdentity> {
    static CACHE: LazyLock<Mutex<HashMap<String, (Instant, TargetIdentity)>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let now = Instant::now();
    let mut missing = Vec::new();
    let mut result = HashMap::new();
    {
        let cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        for host in hosts {
            if let Some((at, identity)) = cache.get(&host.target)
                && now.duration_since(*at) < KEY_CACHE_TTL
            {
                result.insert(host.target.clone(), identity.clone());
            } else if !missing.contains(&host.target) {
                missing.push(host.target.clone());
            }
        }
    }
    if missing.is_empty() {
        return result;
    }
    let mut fetched = Vec::with_capacity(missing.len());
    for target in missing {
        let keys = sheprd_client::known_host_keys(&target).unwrap_or_default();
        let user = sheprd_client::resolve_destination(&target)
            .ok()
            .map(|destination| destination.user);
        let identity = TargetIdentity { user, keys };
        result.insert(target.clone(), identity.clone());
        fetched.push((target, identity));
    }
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.len() + fetched.len() > MAX_CACHED_TARGETS {
        cache.retain(|_, (at, _)| now.duration_since(*at) < KEY_CACHE_TTL);
        if cache.len() + fetched.len() > MAX_CACHED_TARGETS {
            cache.clear();
        }
    }
    for (target, identity) in fetched {
        cache.insert(target, (now, identity));
    }
    result
}

/// Pure deduplication over `hosts` using pre-loaded `identities` (`target ->
/// SSH user + trusted host keys`). Profiles with the same `session` whose
/// targets match, or whose resolved SSH users match and trusted SSH host keys
/// intersect, are merged into one [`GroupedHost`].
pub(crate) fn deduplicate_hosts(
    hosts: Vec<SavedHost>,
    identities: &HashMap<String, TargetIdentity>,
) -> Vec<GroupedHost> {
    let count = hosts.len();
    if count <= 1 {
        return hosts
            .into_iter()
            .map(|canonical| {
                let identity = identities.get(&canonical.target);
                GroupedHost {
                    ssh_user: identity.and_then(|id| id.user.clone()),
                    host_keys: identity.map(|id| id.keys.clone()).unwrap_or_default(),
                    canonical,
                    merged: Vec::new(),
                }
            })
            .collect();
    }
    let mut parent: Vec<usize> = (0..count).collect();
    for left in 0..count {
        for right in (left + 1)..count {
            if hosts[left].session != hosts[right].session {
                continue;
            }
            let same_target = hosts[left].target == hosts[right].target;
            let same_account_and_key = identities
                .get(&hosts[left].target)
                .zip(identities.get(&hosts[right].target))
                .is_some_and(|(a, b)| {
                    a.user.is_some()
                        && a.user == b.user
                        && crate::fleet::saved::keys_intersect(&a.keys, &b.keys)
                });
            if same_target || same_account_and_key {
                union(&mut parent, left, right);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..count {
        let root = find(&mut parent, index);
        groups.entry(root).or_default().push(index);
    }
    let mut ordered: Vec<Vec<usize>> = groups.into_values().collect();
    ordered.sort_by_key(|indices| indices[0]);

    let mut slots: Vec<Option<SavedHost>> = hosts.into_iter().map(Some).collect();
    ordered
        .into_iter()
        .filter_map(|indices| {
            let best = pick_canonical(&indices, &slots)?;
            let mut host_keys = Vec::new();
            let mut merged = Vec::new();
            for &index in &indices {
                if let Some(entry) = &slots[index]
                    && let Some(identity) = identities.get(&entry.target)
                {
                    for key in &identity.keys {
                        if !host_keys.contains(key) {
                            host_keys.push(key.clone());
                        }
                    }
                }
                if index != best
                    && let Some(entry) = slots[index].take()
                {
                    merged.push(MergedProfile {
                        id: entry.id,
                        target: entry.target,
                        session: entry.session,
                        enabled: entry.enabled,
                    });
                }
            }
            let canonical = slots[best].take()?;
            let ssh_user = identities
                .get(&canonical.target)
                .and_then(|identity| identity.user.clone());
            Some(GroupedHost {
                canonical,
                ssh_user,
                host_keys,
                merged,
            })
        })
        .collect()
}

/// Picks the canonical profile in a duplicate group: prefers an enabled
/// profile over a paused one (so a paused duplicate never disables an active
/// host), then a non-relay profile (so a user's existing Tailscale/SSH device
/// keeps its ID, tags, theme, and tabs), then earliest catalog position.
fn pick_canonical(indices: &[usize], slots: &[Option<SavedHost>]) -> Option<usize> {
    indices.iter().copied().min_by_key(|&index| {
        let entry = slots[index].as_ref();
        let disabled = entry.is_none_or(|h| !h.enabled);
        let relay = entry.is_some_and(|h| sheprd_client::relay_host::is_relay_target(&h.target));
        (disabled, relay, index)
    })
}

fn find(parent: &mut [usize], mut node: usize) -> usize {
    while parent[node] != node {
        parent[node] = parent[parent[node]];
        node = parent[node];
    }
    node
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        parent[rb] = ra;
    }
}
