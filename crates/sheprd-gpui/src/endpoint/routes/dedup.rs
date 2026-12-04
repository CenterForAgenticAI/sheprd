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

/// One deduplicated host produced from one or more `SavedHost` catalog entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupedHost {
    /// The canonical profile kept as this host's primary `Endpoint`.
    pub(crate) canonical: SavedHost,
    /// Union of trusted SSH host keys (`TYPE BASE64`) across the group.
    pub(crate) host_keys: Vec<String>,
    /// Additional saved profiles collapsed into this single host.
    pub(crate) merged: Vec<MergedProfile>,
}

/// Loads (with a short bounded cache) trusted SSH host keys for every `hosts`
/// entry and collapses duplicates sharing a session and any trusted host key.
/// Blocking: call only from the background catalog loader thread.
pub(crate) fn group_saved_hosts(hosts: Vec<SavedHost>) -> Vec<GroupedHost> {
    let keys = load_cached_keys(&hosts);
    deduplicate_hosts(hosts, &keys)
}

fn load_cached_keys(hosts: &[SavedHost]) -> HashMap<String, Vec<String>> {
    static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Vec<String>)>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let now = Instant::now();
    let mut missing = Vec::new();
    let mut result = HashMap::new();
    {
        let cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        for host in hosts {
            if let Some((at, keys)) = cache.get(&host.target)
                && now.duration_since(*at) < KEY_CACHE_TTL
            {
                if !keys.is_empty() {
                    result.insert(host.target.clone(), keys.clone());
                }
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
        if !keys.is_empty() {
            result.insert(target.clone(), keys.clone());
        }
        fetched.push((target, keys));
    }
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if cache.len() + fetched.len() > MAX_CACHED_TARGETS {
        cache.retain(|_, (at, _)| now.duration_since(*at) < KEY_CACHE_TTL);
        if cache.len() + fetched.len() > MAX_CACHED_TARGETS {
            cache.clear();
        }
    }
    for (target, keys) in fetched {
        cache.insert(target, (now, keys));
    }
    result
}

/// Pure deduplication over `hosts` using pre-loaded `keys` (`target -> host keys`).
/// Profiles with the same `session` whose targets match or whose trusted SSH
/// host keys intersect are merged into one [`GroupedHost`].
pub(crate) fn deduplicate_hosts(
    hosts: Vec<SavedHost>,
    keys: &HashMap<String, Vec<String>>,
) -> Vec<GroupedHost> {
    let count = hosts.len();
    if count <= 1 {
        return hosts
            .into_iter()
            .map(|canonical| {
                let host_keys = keys.get(&canonical.target).cloned().unwrap_or_default();
                GroupedHost {
                    canonical,
                    host_keys,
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
            let same_key = keys
                .get(&hosts[left].target)
                .zip(keys.get(&hosts[right].target))
                .is_some_and(|(a, b)| crate::fleet::saved::keys_intersect(a, b));
            if same_target || same_key {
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
                    && let Some(entry_keys) = keys.get(&entry.target)
                {
                    for key in entry_keys {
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
            Some(GroupedHost {
                canonical,
                host_keys,
                merged,
            })
        })
        .collect()
}

/// Picks the canonical profile in a duplicate group: prefers an enabled
/// non-relay profile (so a user's existing Tailscale/SSH device keeps its ID,
/// tags, theme, and tabs), then any non-relay profile, then enabled, then
/// earliest catalog position.
fn pick_canonical(indices: &[usize], slots: &[Option<SavedHost>]) -> Option<usize> {
    indices.iter().copied().min_by_key(|&index| {
        let entry = slots[index].as_ref();
        let relay = entry.is_some_and(|h| sheprd_client::relay_host::is_relay_target(&h.target));
        let disabled = entry.is_none_or(|h| !h.enabled);
        (relay, disabled, index)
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
