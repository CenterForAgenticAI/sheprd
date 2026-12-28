//! Counters for webhooks forwarded at the relay's own name (`crate::hooks`).
//!
//! Nothing is written down and a restart starts over. Routes and repository
//! names are never kept or placed in a series: each is reduced to a hash under
//! a per-process key drawn when the relay starts, and only the distinct counts
//! leave this module.

use crate::{
    RouteId,
    ops::metrics::{family, single},
};
use serde::de::{self, Deserialize, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};
use std::{
    collections::{HashMap, HashSet},
    fmt::{self, Write as _},
    hash::{BuildHasher as _, Hash, RandomState},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

/// The most distinct hosts or repositories tracked in memory, bounding memory
/// to a few MiB.
pub(crate) const MAX_TRACKED: usize = 131_072;
pub(crate) const DAY_S: u64 = 24 * 60 * 60;
pub(crate) const WEEK_S: u64 = 7 * DAY_S;
/// Maximum byte length of a repository name read from a webhook payload.
const MAX_REPO_NAME: usize = 256;

/// Counts for one distinct-entity tracker at a point in time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct DistinctCounts {
    /// Distinct entries seen since the relay started.
    pub total: u64,
    /// Distinct entries seen within the last 24 hours.
    pub active_day: u64,
    /// Distinct entries seen within the last 7 days.
    pub active_week: u64,
}

/// Bounded in-memory distinct counter for keyed `u64` hashes.
#[derive(Default)]
struct Distinct {
    seen: HashSet<u64>,
    /// Last-seen monotonic seconds for each recent hash.
    recent: HashMap<u64, u64>,
    /// Earliest second when a full `recent` map can drop an entry older than
    /// [`WEEK_S`], avoiding scans while every slot is still fresh.
    sweep_at_s: u64,
}

impl Distinct {
    fn record(&mut self, key: u64, now_s: u64) {
        self.record_with_cap(key, now_s, MAX_TRACKED);
    }

    fn record_with_cap(&mut self, key: u64, now_s: u64, cap: usize) {
        if self.seen.len() < cap || self.seen.contains(&key) {
            self.seen.insert(key);
        }
        if let Some(last_s) = self.recent.get_mut(&key) {
            *last_s = (*last_s).max(now_s);
            return;
        }
        if self.recent.len() >= cap {
            if now_s >= self.sweep_at_s {
                self.recent
                    .retain(|_, last_s| now_s.saturating_sub(*last_s) < WEEK_S);
                self.sweep_at_s = self
                    .recent
                    .values()
                    .min()
                    .map_or(0, |oldest_s| oldest_s.saturating_add(WEEK_S));
            }
            if self.recent.len() >= cap {
                return;
            }
        }
        self.sweep_at_s = self.sweep_at_s.min(now_s.saturating_add(WEEK_S));
        self.recent.insert(key, now_s);
    }

    fn counts(&self, now_s: u64) -> DistinctCounts {
        let within = |window: u64| {
            self.recent
                .values()
                .filter(|last_s| now_s.saturating_sub(**last_s) < window)
                .count() as u64
        };
        DistinctCounts {
            total: self.seen.len() as u64,
            active_day: within(DAY_S),
            active_week: within(WEEK_S),
        }
    }
}

#[derive(Default)]
struct Sets {
    hosts: Distinct,
    repositories: Distinct,
}

/// Forwarded webhook counters and distinct host/repository trackers.
pub struct Webhooks {
    forwarded: AtomicU64,
    host_hasher: RandomState,
    repo_hasher: RandomState,
    sets: Mutex<Sets>,
}

impl Default for Webhooks {
    fn default() -> Self {
        Self {
            forwarded: AtomicU64::default(),
            host_hasher: RandomState::new(),
            repo_hasher: RandomState::new(),
            sets: Mutex::default(),
        }
    }
}

/// Counts only: keyed hashes never appear in debug output.
impl fmt::Debug for Webhooks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sets = self.sets();
        formatter
            .debug_struct("Webhooks")
            .field("forwarded", &self.forwarded.load(Relaxed))
            .field("hosts", &sets.hosts.seen.len())
            .field("repositories", &sets.repositories.seen.len())
            .finish()
    }
}

/// Canonical repository identifier extracted from a webhook body before hashing.
#[derive(Debug, Eq, Hash, PartialEq)]
enum RepoKey {
    Name(String),
    Id(u64),
}

impl Webhooks {
    fn sets(&self) -> MutexGuard<'_, Sets> {
        self.sets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Extracts the repository identifier from a webhook `body` (JSON, or
    /// GitHub's `payload=...` form encoding when `form` is true) and hashes it
    /// immediately under this process's random key.
    #[must_use]
    pub fn hash_repository(&self, body: &[u8], form: bool) -> Option<u64> {
        let key = extract_repository(body, form)?;
        Some(self.repo_hasher.hash_one(&key))
    }

    /// Records a forwarded webhook accepted by `route` at `now_s` seconds
    /// since the relay started.
    pub fn record_at(&self, route: &RouteId, repo_hash: Option<u64>, now_s: u64) {
        self.forwarded.fetch_add(1, Relaxed);
        let host_hash = self.host_hasher.hash_one(route);
        let mut sets = self.sets();
        sets.hosts.record(host_hash, now_s);
        if let Some(repo_hash) = repo_hash {
            sets.repositories.record(repo_hash, now_s);
        }
    }

    /// Renders this module's Prometheus families at `now_s` seconds since the
    /// relay started.
    pub(super) fn render_at(&self, out: &mut String, now_s: u64) {
        let forwarded = self.forwarded.load(Relaxed);
        let (hosts, repositories) = {
            let sets = self.sets();
            (sets.hosts.counts(now_s), sets.repositories.counts(now_s))
        };
        single(
            out,
            "sheprd_relay_webhooks_forwarded_total",
            "counter",
            "Webhooks forwarded to a listening computer.",
            forwarded,
        );
        single(
            out,
            "sheprd_relay_webhook_hosts",
            "gauge",
            "Distinct hosts webhooks were forwarded to since the relay started.",
            hosts.total,
        );
        render_windows(
            out,
            "sheprd_relay_webhook_active_hosts",
            "Distinct hosts webhooks were forwarded to within the window, since the relay started.",
            hosts,
        );
        single(
            out,
            "sheprd_relay_webhook_repositories",
            "gauge",
            "Distinct repositories webhooks were forwarded for since the relay started.",
            repositories.total,
        );
        render_windows(
            out,
            "sheprd_relay_webhook_active_repositories",
            "Distinct repositories webhooks were forwarded for within the window, since the relay started.",
            repositories,
        );
    }
}

fn render_windows(out: &mut String, name: &str, help: &str, counts: DistinctCounts) {
    family(out, name, "gauge", help);
    for (window, count) in [("24h", counts.active_day), ("7d", counts.active_week)] {
        let _ = writeln!(out, "{name}{{window=\"{window}\"}} {count}");
    }
}

/// Extracts a normalized repository identifier from a webhook JSON body (or
/// `application/x-www-form-urlencoded` `payload=...`), skipping all other
/// fields without allocating them.
fn extract_repository(body: &[u8], form: bool) -> Option<RepoKey> {
    if form {
        let decoded = decode_form_payload(body)?;
        return parse_repository(&decoded);
    }
    parse_repository(body)
}

fn decode_form_payload(body: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(body).ok()?;
    let payload = text
        .split('&')
        .find_map(|pair| pair.strip_prefix("payload="))?;
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = payload.get(at + 1..at + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 2;
            }
            other => out.push(other),
        }
        at += 1;
    }
    Some(out)
}

fn parse_repository(json: &[u8]) -> Option<RepoKey> {
    let mut deserializer = serde_json::Deserializer::from_slice(json);
    let found = PayloadSeed.deserialize(&mut deserializer).ok()?;
    found.into_key()
}

#[derive(Default)]
struct FoundRepo {
    full_name: Option<String>,
    id: Option<u64>,
    project_path: Option<String>,
}

impl FoundRepo {
    fn into_key(self) -> Option<RepoKey> {
        if let Some(name) = self.full_name.or(self.project_path) {
            return Some(RepoKey::Name(name));
        }
        self.id.map(RepoKey::Id)
    }
}

fn normalize_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_REPO_NAME {
        return None;
    }
    Some(trimmed.to_lowercase())
}

struct PayloadSeed;

impl<'de> DeserializeSeed<'de> for PayloadSeed {
    type Value = FoundRepo;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        struct TopVisitor;
        impl<'de> Visitor<'de> for TopVisitor {
            type Value = FoundRepo;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut found = FoundRepo::default();
                while let Some(key) = map.next_key::<FieldKey>()? {
                    match key {
                        FieldKey::Repository => {
                            let repo = map.next_value::<RepoObj>()?;
                            if repo.full_name.is_some() {
                                found.full_name = repo.full_name;
                            }
                            if repo.id.is_some() {
                                found.id = repo.id;
                            }
                        }
                        FieldKey::Project => {
                            let project = map.next_value::<ProjectObj>()?;
                            if project.path_with_namespace.is_some() {
                                found.project_path = project.path_with_namespace;
                            }
                        }
                        FieldKey::Other => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(found)
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(FoundRepo::default())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(FoundRepo::default())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(FoundRepo::default())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(FoundRepo::default())
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(FoundRepo::default())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(FoundRepo::default())
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(FoundRepo::default())
            }
        }
        deserializer.deserialize_any(TopVisitor)
    }
}

enum FieldKey {
    Repository,
    Project,
    Other,
}

impl<'de> Deserialize<'de> for FieldKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = FieldKey;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a key")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(match value {
                    "repository" => FieldKey::Repository,
                    "project" => FieldKey::Project,
                    _ => FieldKey::Other,
                })
            }
        }
        deserializer.deserialize_str(KeyVisitor)
    }
}

#[derive(Default)]
struct RepoObj {
    full_name: Option<String>,
    id: Option<u64>,
}

impl<'de> Deserialize<'de> for RepoObj {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RepoVisitor;
        impl<'de> Visitor<'de> for RepoVisitor {
            type Value = RepoObj;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a repository object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut repo = RepoObj::default();
                while let Some(key) = map.next_key::<RepoField>()? {
                    match key {
                        RepoField::FullName => {
                            if let Some(name) = map.next_value::<OptName>()?.0 {
                                repo.full_name = Some(name);
                            }
                        }
                        RepoField::Id => {
                            if let Some(id) = map.next_value::<OptU64>()?.0 {
                                repo.id = Some(id);
                            }
                        }
                        RepoField::Other => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(repo)
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RepoObj::default())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RepoObj::default())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RepoObj::default())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RepoObj::default())
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(RepoObj::default())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RepoObj::default())
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(RepoObj::default())
            }
        }
        deserializer.deserialize_any(RepoVisitor)
    }
}

enum RepoField {
    FullName,
    Id,
    Other,
}

impl<'de> Deserialize<'de> for RepoField {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = RepoField;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a repository field")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(match value {
                    "full_name" => RepoField::FullName,
                    "id" => RepoField::Id,
                    _ => RepoField::Other,
                })
            }
        }
        deserializer.deserialize_str(KeyVisitor)
    }
}

#[derive(Default)]
struct ProjectObj {
    path_with_namespace: Option<String>,
}

impl<'de> Deserialize<'de> for ProjectObj {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ProjectVisitor;
        impl<'de> Visitor<'de> for ProjectVisitor {
            type Value = ProjectObj;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a project object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut project = ProjectObj::default();
                while let Some(key) = map.next_key::<ProjectField>()? {
                    match key {
                        ProjectField::PathWithNamespace => {
                            if let Some(name) = map.next_value::<OptName>()?.0 {
                                project.path_with_namespace = Some(name);
                            }
                        }
                        ProjectField::Other => {
                            let _ = map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(project)
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(ProjectObj::default())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(ProjectObj::default())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(ProjectObj::default())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(ProjectObj::default())
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(ProjectObj::default())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(ProjectObj::default())
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(ProjectObj::default())
            }
        }
        deserializer.deserialize_any(ProjectVisitor)
    }
}

enum ProjectField {
    PathWithNamespace,
    Other,
}

impl<'de> Deserialize<'de> for ProjectField {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;
        impl Visitor<'_> for KeyVisitor {
            type Value = ProjectField;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a project field")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(match value {
                    "path_with_namespace" => ProjectField::PathWithNamespace,
                    _ => ProjectField::Other,
                })
            }
        }
        deserializer.deserialize_str(KeyVisitor)
    }
}

/// Reads a bounded non-empty normalized string, ignoring any other JSON type.
struct OptName(Option<String>);

impl<'de> Deserialize<'de> for OptName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NameVisitor;
        impl<'de> Visitor<'de> for NameVisitor {
            type Value = OptName;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string or ignored value")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(OptName(normalize_name(value)))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(OptName(None))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(OptName(None))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(OptName(None))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(OptName(None))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OptName(None))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(OptName(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(OptName(None))
            }
        }
        deserializer.deserialize_any(NameVisitor)
    }
}

/// Reads an unsigned integer, ignoring any other JSON type.
struct OptU64(Option<u64>);

impl<'de> Deserialize<'de> for OptU64 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct U64Visitor;
        impl<'de> Visitor<'de> for U64Visitor {
            type Value = OptU64;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an unsigned integer or ignored value")
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(OptU64(Some(value)))
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(OptU64(u64::try_from(value).ok()))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(OptU64(None))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(OptU64(None))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(OptU64(None))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OptU64(None))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(OptU64(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(OptU64(None))
            }
        }
        deserializer.deserialize_any(U64Visitor)
    }
}

#[cfg(test)]
mod tests;
