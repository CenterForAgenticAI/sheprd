//! Blocking PR read coordination. Installed by the desktop and its daemon.
//! Only the local reader sees GitHub credentials or unsealed responses.
mod checkout;
#[cfg(test)]
mod tests;
pub(super) use checkout::Cached;
mod disk;
mod seal;
pub mod wire;

use super::{
    PullRequest,
    fetch::{Ask, Target},
};
use crate::{Error, ServerToken};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use disk::Disk;
use moonkit_github::{self as mk, UnixMillis};
use seal::Keys;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{
        OnceLock,
        atomic::{AtomicI64, Ordering},
    },
    time::{Duration, Instant},
};
use wire::{Action, Decision, Exchange, Id, Reply, Sealed};

type SendRequest<'a> = dyn Fn(Exchange) -> Reply + Send + Sync + 'a;
static SEND: OnceLock<(std::path::PathBuf, Box<SendRequest<'static>>)> = OnceLock::new();
static AFTER: AtomicI64 = AtomicI64::new(0);
const REUSE_MS: i64 = 45_000;
const RETAIN_MS: i64 = 86_400_000;

/// Install the local daemon transport once, before any PR workers start.
pub fn install(
    state: std::path::PathBuf,
    send: impl Fn(Exchange) -> Reply + Send + Sync + 'static,
) {
    let _ = SEND.set((state.join("github-cache"), Box::new(send)));
}

/// Called on the UI thread for explicit requests, writes and webhook nudges.
/// No pre-change reply may satisfy the next refresh, even within the same tick.
pub fn invalidate_reads() {
    if SEND.get().is_none() {
        return;
    }
    AFTER.fetch_max(now().0.saturating_add(1), Ordering::Relaxed);
}

/// Fence in-flight responses synchronously. SQLite work belongs off the UI thread.
pub(crate) fn sign_out(profile: &crate::Profile) {
    let Some((root, _)) = SEND.get() else { return };
    invalidate_reads();
    let token = ServerToken::new(profile.server.clone(), profile.token.clone());
    let _ = std::thread::Builder::new()
        .name("github-cache-signout".into())
        .spawn(move || {
            let Some(keys) = Keys::new(&token) else {
                return;
            };
            if let Some(account) = keys.scope(&token.server)
                && let Some(disk) = checked(Disk::open(root))
            {
                checked(disk.forget(&account, &keys.account));
            }
        });
}

impl Keys {
    fn scope(&self, server: &crate::Server) -> Option<mk::Account> {
        mk::Account::new(server.host(), &URL_SAFE_NO_PAD.encode(self.account)).ok()
    }
}

fn now() -> UnixMillis {
    UnixMillis(chrono::Utc::now().timestamp_millis())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Disk,
    Fleet,
    Network,
}

/// A batch reserves its misses together, so existing aliases stay batched.
pub(super) struct Reads<'a> {
    send: &'a SendRequest<'a>,
    keys: Keys,
    account: mk::Account,
    disk: Disk,
    ticket: [u8; 16],
    since: i64,
    began: i64,
    hits: BTreeMap<Id, (Sealed, Origin)>,
    waiting: Vec<Id>,
    owned: BTreeMap<Id, Option<Sealed>>,
    until: Option<UnixMillis>,
    fallback: Vec<(super::Input, Target)>,
    lease: Option<mk::Lease>,
}

impl Reads<'static> {
    pub(super) fn start(token: &ServerToken) -> Option<Self> {
        if crate::transport::installed() {
            return None;
        }
        let (root, send) = SEND.get()?;
        Self::open(token, root, send.as_ref())
    }
}

impl<'a> Reads<'a> {
    fn open(
        token: &ServerToken,
        root: &std::path::Path,
        send: &'a SendRequest<'a>,
    ) -> Option<Self> {
        let keys = Keys::new(token)?;
        let account = keys.scope(&token.server)?;
        let disk = checked(Disk::open(root))?;
        let until = checked(disk.limit(&account, None))?;
        let mut ticket = [0; 16];
        getrandom::fill(&mut ticket).ok()?;
        Some(Self {
            send,
            keys,
            account,
            disk,
            ticket,
            until,
            fallback: Vec::new(),
            lease: None,
            began: now().0,
            since: now()
                .0
                .saturating_sub(REUSE_MS)
                .max(AFTER.load(Ordering::Relaxed)),
            hits: BTreeMap::new(),
            waiting: Vec::new(),
            owned: BTreeMap::new(),
        })
    }

    pub(super) fn target(&self, target: &Target) -> Option<Id> {
        let owner = target.owner.to_ascii_lowercase();
        let repo = target.repo.to_ascii_lowercase();
        match &target.ask {
            Ask::Number(n) => self.keys.id(("number", owner, repo, n)),
            Ask::Branch { branch, head } => self.keys.id((
                "branch",
                owner,
                repo,
                branch,
                head.as_ref().map(|h| {
                    (
                        h.owner.to_ascii_lowercase(),
                        h.repo.to_ascii_lowercase(),
                        &h.branch,
                    )
                }),
            )),
        }
    }

    fn exchange(&self, action: Action) -> Reply {
        (self.send)(Exchange {
            account: self.keys.account,
            ticket: self.ticket,
            action,
        })
    }

    pub(super) fn acquire(
        &mut self,
        ids: impl IntoIterator<Item = Id>,
        cancelled: &impl Fn() -> bool,
    ) {
        let mut missing = Vec::new();
        for id in ids {
            if let Some(local) =
                checked(self.disk.read(&id, self.began.saturating_sub(RETAIN_MS))).flatten()
                && local.at <= self.began
            {
                self.hits.insert(id, (local, Origin::Disk));
            }
            if self.hits.get(&id).is_none_or(|(v, _)| v.at < self.since) && !missing.contains(&id) {
                missing.push(id);
            }
        }
        // Join a concurrent refresh without holding a SQLite or fleet lock.
        // A partition or an older daemon must not prevent a local read.
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut delay = Duration::from_millis(100);
        while !missing.is_empty() && !cancelled() {
            let Reply::Read { slots, pause } = self.exchange(Action::Acquire {
                keys: missing.clone(),
                since: self.since,
            }) else {
                break;
            };
            if slots.len() != missing.len() {
                break;
            }
            if let Some(pause) = pause
                && self.keys.open::<()>(&self.keys.account, &pause).is_some()
            {
                self.pause(UnixMillis(pause.at));
            }
            let mut waiting = Vec::new();
            for (id, slot) in missing.into_iter().zip(slots) {
                match slot {
                    Decision::Fetch => {
                        self.owned.insert(id, None);
                    }
                    Decision::Hit(hit) => {
                        if (hit.at >= self.since || self.paused().is_some())
                            && hit.at >= self.began.saturating_sub(RETAIN_MS)
                            && hit.at <= now().0
                            && self
                                .hits
                                .get(&id)
                                .is_none_or(|(known, _)| known.at < hit.at)
                        {
                            self.hits.insert(id, (hit, Origin::Fleet));
                        }
                    }
                    Decision::Wait => waiting.push(id),
                }
            }
            self.waiting.clone_from(&waiting);
            missing = waiting;
            if missing.is_empty() || self.until.is_some() || Instant::now() + delay >= deadline {
                break;
            }
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_millis(800));
        }
        // A nudge during coordination invalidates pre-change reads. Keep
        // the old start time in that case so this batch cannot republish.
        if self.began >= AFTER.load(Ordering::Relaxed) {
            self.began = now().0;
        }
    }

    fn pause(&mut self, until: UnixMillis) {
        let limit = mk::Limit::Retry(mk::Resource::GraphQl, until);
        self.until = self.until.max(Some(until));
        if let Some(recorded) = checked(self.disk.limit(&self.account, Some(limit))) {
            self.until = self.until.max(recorded);
        }
    }

    pub(super) fn paused(&self) -> Option<Duration> {
        let delay = self.until?.0.saturating_sub(now().0);
        (delay > 0).then(|| Duration::from_millis(delay as u64))
    }

    pub(super) fn hit(
        &mut self,
        id: Id,
        parse: impl FnOnce(Value) -> Option<super::Result>,
    ) -> Option<(Option<PullRequest>, Duration)> {
        let (sealed, origin) = self.hits.get(&id)?;
        if sealed.at < AFTER.load(Ordering::Relaxed) {
            return None;
        }
        let stale = sealed.at < self.since;
        if stale && self.paused().is_none() {
            return None;
        }
        let pr = parse(self.keys.open(&id, sealed)?)?.ok()?;
        match &pr {
            Some(value) => {
                let report = disk::report(&self.account, value, sealed.at, "fleet")?;
                if !checked(self.disk.accept(report, *origin, None))? {
                    return None;
                }
            }
            None if self.paused().is_some() => return None,
            None => {}
        }
        if *origin == Origin::Fleet {
            checked(self.disk.save(&id, &self.keys.account, sealed));
        }
        Some((
            pr,
            Duration::from_millis(now().0.saturating_sub(sealed.at).max(0) as u64),
        ))
    }

    pub(super) fn remember(&mut self, id: Id, pr: &PullRequest, response: &Value) {
        if self.began < AFTER.load(Ordering::Relaxed) {
            return;
        }
        let Some(report) = disk::report(&self.account, pr, self.began, "local") else {
            return;
        };
        if checked(
            self.disk
                .accept(report, Origin::Network, self.lease.as_ref()),
        ) != Some(true)
        {
            return;
        }
        self.publish(id, response);
    }

    fn publish(&mut self, id: Id, response: &Value) {
        if self.began < AFTER.load(Ordering::Relaxed) {
            return;
        }
        let Some(sealed) = self.keys.seal(&id, self.began, response) else {
            return;
        };
        checked(self.disk.save(&id, &self.keys.account, &sealed));
        if let Some(result) = self.owned.get_mut(&id) {
            *result = Some(sealed);
        }
    }

    pub(super) fn complete(
        mut self,
        token: &ServerToken,
        refused: bool,
        denied: bool,
        cooldown: &mut Option<Duration>,
    ) {
        if let Some(lease) = &self.lease {
            checked(self.disk.release(lease));
        }
        if self.began < AFTER.load(Ordering::Relaxed) {
            self.owned.values_mut().for_each(|v| *v = None);
        }
        if denied {
            invalidate_reads();
            checked(self.disk.forget(&self.account, &self.keys.account));
            self.owned.values_mut().for_each(|v| *v = None);
        } else {
            if let crate::quota::Observation::Ready(Some(q)) = crate::quota::latest(&token.token)
                && let Some(reset) = q.reset
            {
                let limit = mk::Limit::Primary(
                    mk::Resource::GraphQl,
                    mk::Quota {
                        reset: UnixMillis(reset.timestamp_millis()),
                        limit: q.limit,
                        remaining: q.remaining,
                    },
                );
                if let Some(until) = checked(self.disk.limit(&self.account, Some(limit))) {
                    self.until = self.until.max(until);
                }
            }
            if refused {
                let wait = cooldown
                    .unwrap_or(Duration::from_secs(60))
                    .min(Duration::from_secs(86400));
                self.pause(UnixMillis(now().0.saturating_add(wait.as_millis() as i64)));
            }
        }
        *cooldown = (*cooldown).max(self.paused());
        if self.owned.is_empty() {
            return;
        }
        let pause = self
            .until
            .and_then(|until| self.keys.seal(&self.keys.account, until.0, &()));
        let mut room = wire::MAX_FRAME / 2;
        let results = std::mem::take(&mut self.owned)
            .into_iter()
            .map(|(id, v)| {
                let value = v.filter(|s| s.data.len() <= room);
                room -= value.as_ref().map_or(0, |s| s.data.len());
                (id, value)
            })
            .collect();
        self.exchange(Action::Finish { results, pause });
    }
}

fn checked<T>(value: mk::Result<T>) -> Option<T> {
    value
        .inspect_err(|error| tracing::warn!(%error, "GitHub cache unavailable"))
        .ok()
}

pub(super) fn denied(error: &Error) -> bool {
    matches!(
        error,
        Error::Authentication
            | Error::Authorization
            | Error::Forbidden
            | Error::RepositoryHidden { .. }
            | Error::Status(401 | 403 | 404)
    )
}

pub(super) fn rate_error(wait: Duration) -> Error {
    Error::RateLimit {
        reset: chrono::TimeDelta::from_std(wait)
            .ok()
            .and_then(|d| chrono::Utc::now().checked_add_signed(d)),
    }
}

/// Read an individual PR by address, using the same parser for all sources.
pub(super) fn numbered(
    mut reads: Option<Reads<'_>>,
    token: &ServerToken,
    address: (&str, &str, u64),
    cancelled: impl Fn() -> bool,
    cooldown: &mut Option<Duration>,
    ask: impl FnOnce(&mut Option<Duration>) -> crate::Result<Value>,
) -> super::Result {
    let (owner, repo, number) = address;
    let parse =
        |response| super::parse::parse_by_number(response, &token.server, owner, repo, number);
    let lookup = reads.as_ref().and_then(|r| {
        r.keys.id((
            "number",
            owner.to_ascii_lowercase(),
            repo.to_ascii_lowercase(),
            number,
        ))
    });
    if let (Some(r), Some(id)) = (&mut reads, lookup) {
        r.acquire([id], &cancelled);
        let hit = r.hit(id, |v| Some(parse(v)));
        let mut waiting = r.waiting.contains(&id);
        if !waiting && hit.is_none() && r.paused().is_none() && !cancelled() {
            match checked(r.disk.begin(&r.account, address)) {
                Some(mk::Refresh::Fetch(lease)) => {
                    r.lease = Some(lease);
                    if r.began >= AFTER.load(Ordering::Relaxed) {
                        r.began = now().0;
                    }
                }
                Some(mk::Refresh::InFlight(_)) => waiting = true,
                Some(mk::Refresh::Paused(until)) => r.until = Some(until),
                Some(mk::Refresh::Fresh) | None => {}
            }
        }
        if waiting || hit.is_some() || r.paused().is_some() || cancelled() {
            let wait = r.paused();
            if let Some(r) = reads.take() {
                r.complete(token, false, false, cooldown);
            }
            if cancelled() {
                return Err(super::Error::Cancelled.into());
            }
            return match (hit, wait) {
                (_, Some(wait)) => Err(rate_error(wait)),
                (Some((pr, _)), None) => Ok(pr),
                (None, None) => Err(super::Error::Refreshing.into()),
            };
        }
    }
    let answer = ask(cooldown);
    let result = answer.and_then(|v| {
        if reads.is_none() {
            return parse(v);
        }
        let pr = parse(v.clone())?;
        if let (Some(r), Some(id)) = (&mut reads, lookup) {
            match &pr {
                Some(pr) => r.remember(id, pr, &v),
                None if v["data"]["repository"]
                    .get("pullRequest")
                    .is_some_and(Value::is_null) =>
                {
                    r.publish(id, &v)
                }
                None => {}
            }
        }
        Ok(pr)
    });
    if let Some(reads) = reads {
        let error = result.as_ref().err();
        reads.complete(
            token,
            matches!(error, Some(Error::RateLimit { .. })),
            error.is_some_and(denied),
            cooldown,
        );
    }
    result
}
