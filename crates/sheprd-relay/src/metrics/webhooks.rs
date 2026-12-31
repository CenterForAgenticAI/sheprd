//! Counters for webhooks forwarded at the relay's own name (`crate::hooks`).
//!
//! Nothing is written down and a restart starts over. Routes and repository
//! names are never kept or placed in a series: each is reduced to a hash under
//! a per-process key drawn when the relay starts, and only the distinct counts
//! leave this module.

use crate::{
    RouteId, labels,
    ops::metrics::{family, series, single},
};
use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::{
    collections::{HashMap, HashSet},
    fmt::{self, Write as _},
    hash::{BuildHasher as _, Hash, RandomState},
    marker::PhantomData,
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
/// Maximum byte length of a repository name, or a server's host name, read from
/// a webhook payload.
const MAX_NAME: usize = 256;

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

labels! {
    /// What became of a webhook sent to the relay's own name.
    WebhookEnd {
        /// The computer took it.
        Accepted => "accepted",
        /// The computer hung up, or gave an answer it may not.
        BadAnswer => "bad_answer",
        /// The relay had no room for a session, however long it tried.
        Busy => "busy",
        /// The relay refused the request itself: its path, type, or size.
        Malformed => "malformed",
        /// No listening computer named the address.
        Offline => "offline",
        /// Too many already waited for the computer.
        QueueFull => "queue_full",
        RateLimited => "rate_limited",
        /// The computer answered with a refusal.
        Refused => "refused",
        Timeout => "timeout",
    }
}

#[derive(Default)]
struct Sets {
    hosts: Distinct,
    repositories: Distinct,
}

/// Forwarded webhook counters and distinct host/repository trackers.
pub struct Webhooks {
    ends: [AtomicU64; WebhookEnd::ALL.len()],
    forwarded: AtomicU64,
    host_hasher: RandomState,
    repo_hasher: RandomState,
    sets: Mutex<Sets>,
    waited: AtomicU64,
}

impl Default for Webhooks {
    fn default() -> Self {
        Self {
            ends: Default::default(),
            forwarded: AtomicU64::default(),
            host_hasher: RandomState::new(),
            repo_hasher: RandomState::new(),
            sets: Mutex::default(),
            waited: AtomicU64::default(),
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

/// A repository named in a webhook body, before hashing. IDs and names are
/// only unique within one server, so the server is part of it.
#[derive(Debug, Eq, Hash, PartialEq)]
struct RepoKey {
    source: Source,
    /// The host in the repository's web address, if the body gives one.
    server: Option<String>,
    repo: Repo,
}

/// The object that named the repository: GitLab sends `project`, the others
/// `repository`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Source {
    Repository,
    Project,
}

/// What stays the same when a repository is renamed or moved comes first.
#[derive(Debug, Eq, Hash, PartialEq)]
enum Repo {
    Id(u64),
    /// Bitbucket's, which sends no numeric ID.
    Uuid(String),
    Name(String),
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

    /// Counts what became of one webhook.
    pub fn ended(&self, end: WebhookEnd) {
        self.ends[end.index()].fetch_add(1, Relaxed);
    }

    /// Counts one the relay had no room for at first.
    pub fn waited(&self) {
        self.waited.fetch_add(1, Relaxed);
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
        series(
            out,
            "sheprd_relay_webhooks_total",
            "counter",
            "Webhooks sent to the relay's own name, by what became of them.",
            "outcome",
            WebhookEnd::ALL,
            WebhookEnd::label,
            |end| self.ends[end.index()].load(Relaxed),
        );
        single(
            out,
            "sheprd_relay_webhooks_waited_total",
            "counter",
            "Webhooks that waited for the relay to have room for a session, whatever became of them.",
            self.waited.load(Relaxed),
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
    let Object(found) = Object::<Found>::deserialize(&mut deserializer).ok()?;
    found.into_key()
}

/// The repository of each kind of object a body may hold.
#[derive(Default)]
struct Found {
    repository: Named,
    project: Named,
}

impl Found {
    /// GitLab sends a `repository` too, without anything that identifies it.
    fn into_key(self) -> Option<RepoKey> {
        self.repository
            .into_key(Source::Repository)
            .or_else(|| self.project.into_key(Source::Project))
    }
}

/// What one `repository` or `project` object says of itself.
#[derive(Default)]
struct Named {
    id: Option<u64>,
    uuid: Option<Name>,
    name: Option<Name>,
    server: Option<Server>,
}

impl Named {
    fn into_key(self, source: Source) -> Option<RepoKey> {
        let repo = self
            .id
            .map(Repo::Id)
            .or(self.uuid.map(|uuid| Repo::Uuid(uuid.0)))
            .or(self.name.map(|name| Repo::Name(name.0)))?;
        Some(RepoKey {
            source,
            server: self.server.map(|server| server.0),
            repo,
        })
    }
}

/// Reads the fields it wants of a JSON object into a `Self`, skipping the
/// rest without keeping them. Any other JSON value reads as the default.
trait Fields: Default {
    fn field<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error>;
}

impl Fields for Found {
    fn field<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        match key {
            "repository" => self.repository = map.next_value::<Object<Named>>()?.0,
            "project" => self.project = map.next_value::<Object<Named>>()?.0,
            _ => {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

impl Fields for Named {
    fn field<'de, A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        match key {
            "id" => self.id = map.next_value::<Scalar<u64>>()?.0,
            "uuid" => self.uuid = map.next_value::<Scalar<Name>>()?.0,
            "full_name" | "path_with_namespace" => {
                self.name = map.next_value::<Scalar<Name>>()?.0;
            }
            "html_url" | "web_url" => self.server = map.next_value::<Scalar<Server>>()?.0,
            _ => {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

struct Object<T>(T);

impl<'de, T: Fields> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);
        impl<'de, T: Fields> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("any JSON value")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut found = T::default();
                while let Some(key) = map.next_key::<String>()? {
                    found.field(&key, &mut map)?;
                }
                Ok(Object(found))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(Object(T::default()))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(Object(T::default()))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(Object(T::default()))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(Object(T::default()))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(Object(T::default()))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Object(T::default()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Object(T::default()))
            }
        }
        deserializer.deserialize_any(ObjectVisitor(PhantomData))
    }
}

/// A value read from one JSON string or unsigned integer.
trait Read: Sized {
    fn from_text(_: &str) -> Option<Self> {
        None
    }
    fn from_number(_: u64) -> Option<Self> {
        None
    }
}

impl Read for u64 {
    fn from_number(number: u64) -> Option<Self> {
        Some(number)
    }
}

/// A trimmed, lowercase name of at most [`MAX_NAME`] bytes.
struct Name(String);

impl Read for Name {
    fn from_text(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty() && text.len() <= MAX_NAME).then(|| Self(text.to_lowercase()))
    }
}

/// The host, and port if any, of a web address.
struct Server(String);

impl Read for Server {
    fn from_text(text: &str) -> Option<Self> {
        let (_, rest) = text.trim().split_once("://")?;
        let host = rest.split(['/', '?', '#']).next()?;
        Name::from_text(host).map(|host| Self(host.0))
    }
}

/// `None` for any JSON value that `T` does not read.
struct Scalar<T>(Option<T>);

impl<'de, T: Read> Deserialize<'de> for Scalar<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ScalarVisitor<T>(PhantomData<T>);
        impl<'de, T: Read> Visitor<'de> for ScalarVisitor<T> {
            type Value = Scalar<T>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("any JSON value")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(Scalar(T::from_text(value)))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(Scalar(T::from_number(value)))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(Scalar(None))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(Scalar(None))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(Scalar(None))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Scalar(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Scalar(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Scalar(None))
            }
        }
        deserializer.deserialize_any(ScalarVisitor(PhantomData))
    }
}

#[cfg(test)]
mod tests;
