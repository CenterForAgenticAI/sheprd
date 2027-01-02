//! Moonkit owns PR revisions, coverage and pauses. A bounded companion table
//! holds the authenticated response needed to re-run Sheprd's identity checks
//! and restore fields like queue position, job URLs and merge methods.
use super::{
    now,
    wire::{Id, Sealed},
};
use crate::pull_request::{Outcome, PullRequest, ReviewDecision, State};
use moonkit_github::{self as mk, Store as _, UnixMillis};
use rusqlite::{Connection, OptionalExtension as _};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

pub(super) struct Disk {
    store: Arc<mk::SqliteStore>,
    views: Connection,
}

impl Disk {
    pub(super) fn open(root: &Path) -> mk::Result<Self> {
        let mut dir = std::fs::DirBuilder::new();
        dir.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            dir.mode(0o700);
        }
        dir.create(root)?;
        let path = std::path::absolute(root.join("pulls.sqlite3"))?;
        // Keep the Moonkit connection warm across batches. Changes to the
        // companion index must not invalidate its SQLite data_version cache.
        static STORE: OnceLock<(PathBuf, Arc<mk::SqliteStore>)> = OnceLock::new();
        let store = match STORE.get() {
            Some((known, store)) if known == &path => Arc::clone(store),
            _ => {
                let store = Arc::new(mk::SqliteStore::open(&path)?);
                let _ = STORE.set((path, Arc::clone(&store)));
                store
            }
        };
        let path = std::path::absolute(root.join("views.sqlite3"))?;
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        if let Err(error) = options.write(true).create_new(true).open(&path)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let views = Connection::open(&path)?;
        views.busy_timeout(Duration::from_millis(500))?;
        views.execute_batch("CREATE TABLE IF NOT EXISTS sheprd_views (
            id BLOB PRIMARY KEY, account BLOB NOT NULL, observed INTEGER NOT NULL, bytes INTEGER NOT NULL, value TEXT NOT NULL
        ); CREATE INDEX IF NOT EXISTS sheprd_views_age ON sheprd_views(observed);")?;
        Ok(Self { store, views })
    }

    pub(super) fn read(&self, id: &Id, since: i64) -> mk::Result<Option<Sealed>> {
        Ok(self
            .views
            .query_row(
                "SELECT observed, value FROM sheprd_views WHERE id=? AND observed>=?
             AND length(CAST(value AS BLOB))<=1048576",
                (id.as_slice(), since),
                |row| {
                    Ok(Sealed {
                        at: row.get(0)?,
                        data: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub(super) fn save(&mut self, id: &Id, account: &Id, value: &Sealed) -> mk::Result<()> {
        let tx = self.views.transaction()?;
        tx.execute("INSERT INTO sheprd_views VALUES (?,?,?,?,?)
            ON CONFLICT(id) DO UPDATE SET observed=excluded.observed,bytes=excluded.bytes,value=excluded.value
            WHERE excluded.observed >= observed",
            (id.as_slice(), account.as_slice(), value.at, value.data.len() as i64, &value.data))?;
        // One pass bounds both many tiny replies and a burst of large ones.
        tx.execute(
            "DELETE FROM sheprd_views WHERE rowid IN (
            SELECT r FROM (SELECT rowid r, observed, row_number() OVER newest n,
            sum(bytes) OVER newest total
            FROM sheprd_views WINDOW newest AS (ORDER BY observed DESC, rowid DESC))
            WHERE n>512 OR total>33554432 OR observed<?)",
            [now().0.saturating_sub(86_400_000)],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn forget(&self, account: &mk::Account, id: &Id) -> mk::Result<()> {
        self.views
            .execute("DELETE FROM sheprd_views WHERE account=?", [id.as_slice()])?;
        self.store.transaction(|cache| {
            cache.forget_account(account);
            Ok(())
        })
    }

    pub(super) fn limit(
        &self,
        account: &mk::Account,
        limit: Option<mk::Limit>,
    ) -> mk::Result<Option<UnixMillis>> {
        self.store.transaction(|cache| {
            let time = now();
            if let Some(limit) = limit {
                cache.record_limit(account, limit, time)?;
            }
            Ok(cache
                .budget(account, mk::Resource::GraphQl, time)
                .paused_until)
        })
    }

    /// By-number reads can also coalesce across local processes when the
    /// daemon is unavailable. A branch has no Moonkit key until GitHub replies.
    pub(super) fn begin(
        &self,
        account: &mk::Account,
        address: (&str, &str, u64),
    ) -> mk::Result<mk::Refresh> {
        let (owner, repo, n) = address;
        let key =
            mk::Scope::new(account.clone(), "pr-read-v1", &format!("{owner}/{repo}"))?.pull(n)?;
        self.store.transaction(|cache| {
            let time = now();
            // A missing projection requires a new observation, even when
            // another view of the same PR already holds summary fields.
            cache.begin(
                &key,
                mk::Resource::GraphQl,
                &[mk::Field::Checks, mk::Field::Review],
                time,
                time,
            )
        })
    }

    pub(super) fn release(&self, lease: &mk::Lease) -> mk::Result<()> {
        self.store.transaction(|cache| {
            cache.release(lease);
            Ok(())
        })
    }

    /// Only restore a projection that still corresponds to the authoritative
    /// revision. A crash between writes can therefore only cause a miss.
    pub(super) fn accept(
        &self,
        report: mk::Report,
        origin: super::Origin,
        lease: Option<&mk::Lease>,
    ) -> mk::Result<bool> {
        self.store.transaction(|cache| {
            let time = now();
            let key = report.key.clone();
            let observed = report.observed;
            if let Some(lease) = lease.filter(|l| l.key() == &key) {
                if !cache.finish(lease, report.clone(), time)? {
                    return Ok(false);
                }
            } else if origin != super::Origin::Disk {
                cache.observe(report.clone(), time)?;
            }
            Ok(cache.get(&key, time).is_some_and(|s| {
                s.summary.observed == observed
                    && s.summary.value == report.summary
                    && s.checks.as_ref().is_some_and(|c| {
                        c.observed == observed && Some(&c.value) == report.checks.as_ref()
                    })
                    && s.review
                        .as_ref()
                        .is_some_and(|r| r.observed == observed && Some(r.value) == report.review)
            }))
        })
    }
}

pub(super) fn report(
    account: &mk::Account,
    pr: &PullRequest,
    at: i64,
    source: &str,
) -> Option<mk::Report> {
    let (_, path) = pr.url.split_once("://")?;
    let (_, path) = path.split_once('/')?;
    let (repo, _) = path.rsplit_once("/pull/")?;
    let scope = mk::Scope::new(account.clone(), "pr-read-v1", repo).ok()?;
    let checks = pr
        .check_list()
        .map(|(name, outcome)| mk::Check {
            name: name.to_owned(),
            outcome: match outcome {
                Outcome::Passed => mk::Outcome::Passed,
                Outcome::Failed => mk::Outcome::Failed,
                Outcome::Skipped => mk::Outcome::Skipped,
                Outcome::Pending => mk::Outcome::Pending,
            },
        })
        .collect();
    Some(mk::Report {
        key: scope.pull(pr.number).ok()?,
        observed: UnixMillis(at),
        source: source.to_owned(),
        summary: mk::Summary {
            title: pr.title.clone(),
            updated_at: UnixMillis(
                chrono::DateTime::parse_from_rfc3339(&pr.updated_at)
                    .ok()?
                    .timestamp_millis(),
            ),
            head_oid: pr.head_ref_oid.clone(),
            head_branch: pr.head_ref_name.clone(),
            base_branch: pr.base_ref_name.clone(),
            state: match pr.state {
                State::Open if pr.is_draft => mk::State::Draft,
                State::Open => mk::State::Open,
                State::Closed => mk::State::Closed,
                State::Merged => mk::State::Merged,
                State::Unknown => return None,
            },
        },
        checks: Some(if pr.checks_truncated {
            mk::Checks::Partial(checks)
        } else {
            mk::Checks::Complete(checks)
        }),
        review: Some(match pr.review_decision {
            ReviewDecision::Approved => mk::Review::Approved,
            ReviewDecision::ChangesRequested => mk::Review::ChangesRequested,
            ReviewDecision::ReviewRequired => mk::Review::Required,
            ReviewDecision::None => mk::Review::Undecided,
        }),
        description: None,
    })
}
