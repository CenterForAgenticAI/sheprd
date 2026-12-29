//! Periodic and on-demand source synchronization for the orchestrator worker.

use super::{
    Access, Error, Provider, Result, SourceKey, SyncState, Worker, beads, gitlab, naming,
    recognize, retry_wait, schedule, sources, ssh_slots, statuses,
};
use chrono::Utc;
use sheprd_client::github_calls::{self, Pace};
use sheprd_github::Tokens;
use sheprd_remote::teleport::Host;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

impl Worker {
    /// Notes what webhooks said changed since the last look.
    pub(super) fn take_nudges(&mut self) {
        for sent in self.nudges.poll(Instant::now()) {
            self.nudged.insert(sent.nudge.repo().to_owned());
        }
    }

    /// Whether the timer reads the GitHub source `key` now (see
    /// [`schedule::github_wait`]), slower as the account's allowance runs
    /// out and not at all while GitHub refuses it.
    fn github_due(&self, key: &SourceKey, tokens: Option<&Tokens>, now: Instant) -> bool {
        let Some(read) = self.github_read.get(key) else {
            return true;
        };
        let owner = key.repository.split('/').next().unwrap_or_default();
        let login = sheprd_github::Server::of_host(&key.host)
            .and_then(|server| Some(tokens?.reader(&server, owner)?.1.to_owned()));
        let pace = login.map_or_else(Pace::default, |login| github_calls::pace(Some(&login)));
        if pace.refused.is_some() {
            return false;
        }
        let repository = key.repository.to_ascii_lowercase();
        let wait = schedule::github_wait(
            self.request.timing.sync,
            self.visible.load(Ordering::Relaxed),
            self.nudges.covers(&repository),
            self.nudged.contains(&repository),
        );
        now.duration_since(*read) >= pace.apply(wait)
    }

    /// Reads every source, as the user asked or an action needs.
    pub(super) fn sync(&mut self, token: Option<&Tokens>) {
        self.github_read.clear();
        self.sync_due(token);
    }

    /// Reads the sources whose time has come.
    pub(super) fn sync_due(&mut self, token: Option<&Tokens>) {
        // A sign-out hides its items before any source is read.
        self.reload_if_changed();
        if self.unreached {
            let found = Host::new(&self.request.target)
                .map_err(|_| Error::UnsupportedHost)
                .and_then(|host| self.find(&host));
            if let Err(error) = found
                && !matches!(error, Error::Cancelled)
            {
                self.snapshot.error = Some(Arc::new(error));
                self.publish();
            }
            // Still unreached: the sources' scripts would not reach it either.
            if self.unreached {
                return;
            }
        }
        self.recognize(gitlab::cli_hosts::read);
        let Some(info) = self.snapshot.repo.clone() else {
            return;
        };
        if !std::mem::take(&mut self.branches_fresh) {
            self.refresh_branches();
        }
        for (key, supported) in sources(&info, self.request.token.as_ref()) {
            if self.cancelled() {
                return;
            }
            let now = Instant::now();
            self.retry.retain(|(_, until)| *until > now);
            if !supported || self.retry.iter().any(|(waiting, _)| *waiting == key) {
                continue;
            }
            if key.provider == Provider::Github {
                if !self.github_due(&key, token, now) {
                    continue;
                }
                // A nudge that comes during the read asks for another.
                self.github_read.insert(key.clone(), now);
                self.nudged.remove(&key.repository.to_ascii_lowercase());
            }
            self.set_syncing(&key);
            self.publish();
            // Only this source's own GitHub reply may set its pause: a delay
            // left by a pull request lookup or another source must not apply.
            self.cooldown = None;
            let state = match self.sync_source(&key, token) {
                // The view shows no sync times, so the log keeps them.
                Ok(state) => {
                    self.failures.remove(&key);
                    tracing::debug!(
                        category = "orchestrator_sync",
                        provider = ?key.provider,
                        host = key.host.as_str(),
                        repository = key.repository.as_str(),
                        elapsed_ms = now.elapsed().as_millis(),
                        state = ?state,
                        "Orchestrator source synced"
                    );
                    state
                }
                Err(Error::Cancelled) => return,
                Err(error) => {
                    // Its backoff alone says when it is read again.
                    self.github_read.remove(&key);
                    let failures = self.failures.entry(key.clone()).or_default();
                    *failures = failures.saturating_add(1);
                    let wait =
                        schedule::backoff(retry_wait(&error, self.cooldown.take()), *failures);
                    tracing::warn!(
                        category = "orchestrator_sync",
                        provider = ?key.provider,
                        host = key.host.as_str(),
                        repository = key.repository.as_str(),
                        retry_in_secs = wait.as_secs(),
                        error = %error,
                        "Orchestrator source sync failed"
                    );
                    self.retry.push((key.clone(), Instant::now() + wait));
                    match &error {
                        // Waits as a failure does, but offers the sign-in.
                        Error::Azure(source) if source.needs_sign_in() => SyncState::SignIn,
                        Error::Gitlab(source) if source.needs_sign_in() => SyncState::SignIn,
                        _ => SyncState::Failed(Arc::new(error)),
                    }
                }
            };
            self.set_state(&key, state);
            if let Err(error) = self.reload() {
                self.snapshot.error = Some(Arc::new(error));
            }
            self.publish();
            self.wal.checkpoint_if_due(self.store.as_ref());
        }
    }

    fn sync_source(&mut self, key: &SourceKey, token: Option<&Tokens>) -> Result<SyncState> {
        let (Some(store), Some(host)) = (self.store.as_mut(), self.host.as_ref()) else {
            return Ok(SyncState::Unsupported);
        };
        let writable = store.access() == Access::ReadWrite;
        match key.provider {
            Provider::Beads => {
                let (items, checkpoint) =
                    ssh_slots::run(&self.request.target, &self.cancelled, || {
                        beads::sync(host, key, &self.cancelled)
                    })?;
                let count = items.len();
                if writable {
                    store.replace_items(key, &items, &checkpoint)?;
                    self.wal.mark_dirty();
                    self.uncached.remove(key);
                } else {
                    self.uncached.insert(key.clone(), items);
                }
                Ok(SyncState::Synced {
                    at: Utc::now(),
                    count,
                })
            }
            Provider::Github => match token {
                Some(tokens) => self.github_listing(key, tokens),
                None => Ok(SyncState::SignIn),
            },
            Provider::Azure => self.sync_azure(key, writable),
            Provider::Gitlab => {
                let previous = store.checkpoint(key)?;
                let listing = self.gitlab_listing(key, previous.as_ref())?;
                let Some(store) = self.store.as_mut() else {
                    return Ok(SyncState::Unsupported);
                };
                let count = listing.items.len();
                if !listing.complete || !writable {
                    self.uncached.insert(key.clone(), listing.items);
                    return Ok(if listing.complete {
                        SyncState::Synced {
                            at: Utc::now(),
                            count,
                        }
                    } else {
                        SyncState::Capped { count }
                    });
                }
                store.replace_items(key, &listing.items, &listing.checkpoint)?;
                self.wal.mark_dirty();
                self.uncached.remove(key);
                Ok(SyncState::Synced {
                    at: Utc::now(),
                    count,
                })
            }
        }
    }

    /// Reads the shown remote as GitLab once glab knows its host, such as
    /// through an `ssh_host` added after the repository was found.
    pub(super) fn recognize(&mut self, cli: impl FnOnce() -> Vec<gitlab::cli_hosts::CliHost>) {
        let Some(mut info) = self.snapshot.repo.clone() else {
            return;
        };
        if recognize(&mut info, cli) {
            self.snapshot.sources = statuses(&info, self.request.token.as_ref());
            self.snapshot.repo = Some(info);
        }
    }

    pub(super) fn set_state(&mut self, key: &SourceKey, state: SyncState) {
        if let Some(status) = self.snapshot.sources.iter_mut().find(|s| s.key == *key) {
            status.state = state;
        }
    }

    /// Reads the repository's item-named local branches into `snapshot.branches`.
    /// Returns whether the stored list changed; the branches last read stay if
    /// git cannot be queried now.
    pub(super) fn refresh_branches(&mut self) -> bool {
        let (Some(info), Some(host)) = (&self.snapshot.repo, &self.host) else {
            return false;
        };
        let (target, cancelled) = (&self.request.target, &self.cancelled);
        match ssh_slots::run(target, cancelled, || {
            naming::local_branches(host, &info.main_root, cancelled)
        }) {
            Ok(branches) => {
                if *self.snapshot.branches == branches {
                    return false;
                }
                self.snapshot.branches = Arc::new(branches);
                true
            }
            Err(error) => {
                tracing::debug!(%error, "Cannot read the branches");
                false
            }
        }
    }
}
