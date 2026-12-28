//! Host-local GitHub reads: phones' only when explicitly enabled, badges
//! also while Sheprd is away ([`badges`]). No desktop credential is
//! imported, persisted, or returned. One blocking reader bounds concurrency
//! across background badges and all paired phones; cache misses are paced.

mod badges;
pub(crate) use badges::badges;

use crate::control::changes::{Answer, Check, CheckLog, Checks, Failure, MAX_CHECKS, Wanted};
use sheprd_github::{
    check_log,
    pr_actions::Target,
    pull_request::{self, Input, Outcome, PullRequest},
};
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(60);
const PACE: Duration = Duration::from_secs(2);
const LIMIT: usize = 128;

#[derive(Default)]
pub(crate) struct Reader {
    /// Phones may read with this computer's sign-in, and the daemon always
    /// looks up badges itself.
    enabled: bool,
    /// The daemon may look up badges while Sheprd is away.
    badges: bool,
    upkeep: badges::Upkeep,
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    entries: Vec<Entry>,
    next: Option<Instant>,
}

struct Entry {
    input: Input,
    head: String,
    repository: [u8; 32],
    until: Instant,
    value: Result<Option<PullRequest>, Failure>,
    logs: Vec<(u64, Result<CheckLog, Failure>)>,
}

impl Reader {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            badges: enabled,
            ..Self::default()
        }
    }

    /// The same, looking up badges while Sheprd is away.
    pub(crate) fn standing_in(mut self, badges: bool) -> Self {
        self.badges |= badges;
        self
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    /// Blocking; callers must use the blocking pool. Busy requests are
    /// refused rather than accumulating threads behind a slow GitHub read.
    pub(crate) fn answer(&self, cwd: &str, wanted: &Wanted) -> Result<Answer, Failure> {
        if !self.enabled {
            return Err(Failure::GitHubSignIn);
        }
        self.answer_using(
            cwd,
            wanted,
            |input| {
                sheprd_github::cli::token()
                    .and_then(|token| pull_request::fetch(input, &token, || false))
            },
            |target, job| {
                sheprd_github::cli::token().and_then(|token| {
                    let token = sheprd_github::ServerToken::github(std::sync::Arc::new(token));
                    check_log::job_log(&token, &target.owner, &target.repo, job)
                })
            },
        )
    }

    fn answer_using(
        &self,
        cwd: &str,
        wanted: &Wanted,
        load: impl FnOnce(&Input) -> sheprd_github::Result<Option<PullRequest>>,
        log: impl FnOnce(&Target, u64) -> sheprd_github::Result<String>,
    ) -> Result<Answer, Failure> {
        self.with_entry_using(cwd, load, |cache, index| {
            let entry = &cache.entries[index];
            let pr = entry.value.as_ref().map_err(|error| *error)?;
            match wanted {
                Wanted::Checks => Ok(Answer::Checks(checks(pr.as_ref()))),
                Wanted::CheckLog { job } => {
                    let pr = pr.as_ref().ok_or(Failure::NoLog)?;
                    if !checks(Some(pr))
                        .checks
                        .iter()
                        .any(|check| check.job == Some(*job))
                    {
                        return Err(Failure::NoLog);
                    }
                    if let Some((_, log)) = entry.logs.iter().find(|(id, _)| id == job) {
                        return log.clone().map(Answer::CheckLog);
                    }
                    let target = Target::for_reading(pr).map_err(failure)?;
                    cache.reserve(Instant::now())?;
                    let result = log(&target, *job);
                    let log = match result {
                        Ok(text) => {
                            let excerpt = check_log::excerpt(&text);
                            if excerpt.is_empty() {
                                Err(Failure::NoLog)
                            } else {
                                Ok(CheckLog { excerpt })
                            }
                        }
                        Err(error) => {
                            cache.pause(&error);
                            Err(failure(error))
                        }
                    };
                    cache.entries[index].logs.push((*job, log.clone()));
                    log.map(Answer::CheckLog)
                }
                _ => Err(Failure::Unreadable),
            }
        })
    }

    pub(crate) fn pull_request(
        &self,
        cwd: &str,
        branch: &str,
    ) -> Result<Option<PullRequest>, Failure> {
        self.with_entry(cwd, |cache, index| {
            let entry = &cache.entries[index];
            if entry.input.branch != branch {
                return Err(Failure::Gone);
            }
            entry.value.clone()
        })
    }

    fn with_entry<T>(
        &self,
        cwd: &str,
        read: impl FnOnce(&mut Cache, usize) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        self.with_entry_using(
            cwd,
            |input| {
                sheprd_github::cli::token()
                    .and_then(|token| pull_request::fetch(input, &token, || false))
            },
            read,
        )
    }

    fn with_entry_using<T>(
        &self,
        cwd: &str,
        load: impl FnOnce(&Input) -> sheprd_github::Result<Option<PullRequest>>,
        read: impl FnOnce(&mut Cache, usize) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        if !self.badges {
            return Err(Failure::GitHubSignIn);
        }
        if cwd.is_empty() || cwd.len() > 4096 {
            return Err(Failure::NoRepository);
        }
        let mut cache = self.cache.try_lock().map_err(|_| Failure::RateLimited)?;
        let cwd = Path::new(cwd);
        let (branch, head, repository) = identity(cwd)?;
        let input = Input {
            checkout: Some(cwd.to_string_lossy().into_owned()),
            repo_key: None,
            branch,
        };
        // Invalidate before pacing: a changed remote must clear its old
        // badge even while an account-wide backoff prevents a new lookup.
        if let Some(index) = cache.entries.iter().position(|entry| {
            entry.input.checkout == input.checkout
                && (entry.input != input || entry.head != head || entry.repository != repository)
        }) {
            cache.entries.remove(index);
            return Err(Failure::Gone);
        }
        let now = Instant::now();
        let index = match cache.entries.iter().position(|e| {
            e.input == input && e.head == head && e.repository == repository && now < e.until
        }) {
            Some(index) => index,
            None => {
                let known_identity = cache.entries.iter().any(|entry| {
                    entry.input == input && entry.head == head && entry.repository == repository
                });
                cache.reserve(now).map_err(|failure| {
                    if known_identity {
                        failure
                    } else {
                        Failure::GitHubPending
                    }
                })?;
                let result = load(&input);
                let value = result.map_err(|error| {
                    cache.pause(&error);
                    failure(error)
                });
                cache
                    .entries
                    .retain(|entry| entry.input.checkout != input.checkout);
                if cache.entries.len() == LIMIT {
                    cache.entries.remove(0);
                }
                cache.entries.push(Entry {
                    input,
                    head,
                    repository,
                    until: Instant::now() + TTL,
                    value,
                    logs: Vec::new(),
                });
                cache.entries.len() - 1
            }
        };
        let answer = read(&mut cache, index);
        let entry = &cache.entries[index];
        // Includes logs and cache hits: no requested read may return or
        // retain data for a checkout that changed while it ran.
        if !identity(cwd).is_ok_and(|(branch, head, repository)| {
            branch == entry.input.branch && head == entry.head && repository == entry.repository
        }) {
            cache.entries.remove(index);
            return Err(Failure::Gone);
        }
        answer
    }
}

fn identity(cwd: &Path) -> Result<(String, String, [u8; 32]), Failure> {
    use sha2::{Digest, Sha256};
    let git = |args: &[&str]| super::local::git(cwd, args).map_err(|_| Failure::NoRepository);
    let branch = git(&["symbolic-ref", "--quiet", "--short", "HEAD"])?
        .trim()
        .to_owned();
    let head = git(&["rev-parse", "--verify", "HEAD"])?.trim().to_owned();
    if branch.len() > 512 {
        return Err(Failure::NoRepository);
    }
    // Include Git's effective settings and arbitrary tracked remotes. Keep
    // only a digest, never values which may themselves contain credentials.
    let config = git(&["config", "--null", "--list", "--includes"])?;
    Ok((branch, head, Sha256::digest(config.as_bytes()).into()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

impl Cache {
    fn reserve(&mut self, now: Instant) -> Result<(), Failure> {
        if self.next.is_some_and(|next| now < next) {
            return Err(Failure::RateLimited);
        }
        self.next = Some(now + PACE);
        Ok(())
    }

    fn pause(&mut self, error: &sheprd_github::Error) {
        // Account-wide, including requests for other repositories and logs.
        let delay = match error {
            sheprd_github::Error::RateLimit { .. } => Duration::from_secs(60 * 60),
            _ => TTL,
        };
        self.next = Some(Instant::now() + delay);
    }
}

fn checks(pr: Option<&PullRequest>) -> Checks {
    let Some(pr) = pr else {
        return Checks::default();
    };
    Checks {
        number: Some(pr.number),
        checks: pr
            .check_details()
            .take(MAX_CHECKS)
            .map(|detail| Check {
                name: detail.name.to_owned(),
                state: detail.outcome.into(),
                job: detail.job.filter(|_| detail.outcome == Outcome::Failed),
                url: detail.url.map(str::to_owned),
            })
            .collect(),
    }
}

fn failure(error: sheprd_github::Error) -> Failure {
    use sheprd_github::Error;
    match error {
        Error::Authentication | Error::Cli(_) | Error::Token => Failure::GitHubSignIn,
        Error::Forbidden | Error::RepositoryHidden { .. } => Failure::GitHubScope,
        Error::RateLimit { .. } => Failure::RateLimited,
        Error::Network(_) | Error::Read(_) | Error::Status(500..=599) => Failure::GitHubUnavailable,
        Error::Status(404 | 410) => Failure::NoLog,
        Error::CheckLog(check_log::Error::TooLong) => Failure::LogTooLong,
        _ => Failure::Unreadable,
    }
}

fn replaces_badge(
    result: &Result<Result<Option<PullRequest>, Failure>, tokio::task::JoinError>,
) -> bool {
    matches!(
        result,
        Ok(Ok(_))
            | Ok(Err(Failure::Gone
                | Failure::NoRepository
                | Failure::GitHubSignIn
                | Failure::GitHubPending
                | Failure::GitHubScope))
    )
}
