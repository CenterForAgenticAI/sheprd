//! Each `on_webhook` trigger's URL token and signing secret, by script path
//! and trigger name. They outlive edits and restarts, so the URL and secret
//! registered with GitHub keep working; a renamed trigger gets new ones.
//! Beside them, each hook's delivery log: what came and what became of it,
//! never a header, nor more of its body than [`DeliveryAbout`], for the last
//! [`KEEP`] deliveries or [`KEEP_SECONDS`], whichever is less. It also keeps
//! a redelivery from running twice across daemon restarts.
//!
//! A repository's own webhook, which only sends nudges, is a row here too:
//! its path is [`REPOSITORY`] and `owner/name`, which no script's can be.

use super::{AgentRow, RunRow, Store};
use crate::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rusqlite::{OptionalExtension, params};
use sheprd_automation::report::{DeliveryAbout, REPOSITORY_WEBHOOK, RunHook};
use std::collections::HashMap;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS hooks (
    path TEXT NOT NULL, name TEXT NOT NULL, token TEXT NOT NULL UNIQUE,
    secret TEXT NOT NULL, created_at INTEGER NOT NULL,
    github_repo TEXT, github_id INTEGER, PRIMARY KEY (path, name));
CREATE TABLE IF NOT EXISTS hook_deliveries (
    id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL, name TEXT NOT NULL,
    delivery TEXT NOT NULL, event TEXT NOT NULL, size INTEGER NOT NULL,
    received_at INTEGER NOT NULL, status INTEGER NOT NULL, outcome TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS hook_deliveries_by_hook ON hook_deliveries (path, name, id);
";

/// What schema 7 adds: whether GitHub was told of the webhook's current
/// token and secret. Kept apart from [`SCHEMA`], which makes schema 6.
pub(crate) const PENDING: &str =
    "ALTER TABLE hooks ADD COLUMN github_pending INTEGER NOT NULL DEFAULT 0;";

/// What schema 8 adds: what a delivery was about, and on each run the
/// delivery it was started for.
pub(crate) const ABOUT: &str = "
ALTER TABLE hook_deliveries ADD COLUMN action TEXT NOT NULL DEFAULT '';
ALTER TABLE hook_deliveries ADD COLUMN branch TEXT NOT NULL DEFAULT '';
ALTER TABLE hook_deliveries ADD COLUMN missed TEXT;
ALTER TABLE hook_deliveries ADD COLUMN found TEXT;
ALTER TABLE runs ADD COLUMN hook TEXT;
CREATE INDEX IF NOT EXISTS runs_by_webhook ON runs (id) WHERE hook IS NOT NULL;
";

/// What schema 9 adds: that an agent's pane closed or its program ended,
/// apart from `done_at`, which an agent idle for long has too.
pub(crate) const CLOSED: &str = "
ALTER TABLE agents ADD COLUMN closed INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS agents_by_pane ON agents (pane, terminals);
";

/// What the path of a repository's own webhook starts with.
const REPOSITORY: &str = "repo:";

/// The outcome of a delivery GitHub was asked for again and not made yet.
pub const REQUESTED: &str = "requested";

/// Deliveries kept per hook, and as many it refused ([`REFUSED`]).
pub const KEEP: i64 = 100;
/// The refused deliveries shown beside the others, newest first.
pub const SHOW_REFUSED: i64 = 3;
/// The outcomes of deliveries nobody signed. Anyone with the URL can cause
/// them, so they never push out what a hook did.
const REFUSED: &str = "outcome IN ('unsigned', 'not_github')";
/// How long GitHub is given to make a delivery it was asked for again.
#[cfg(unix)]
pub const REQUEST_SECONDS: i64 = 600;
/// How long a delivery is kept.
#[cfg(any(unix, test))]
pub const KEEP_SECONDS: i64 = 7 * 86_400;

/// One delivery a hook got, and what became of it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DeliveryRow {
    /// `X-GitHub-Delivery`, or empty.
    pub delivery: String,
    /// `X-GitHub-Event`, or empty.
    pub event: String,
    /// The body's size in bytes.
    pub size: u64,
    pub received_at: i64,
    /// What it was answered.
    pub status: u16,
    /// Why: `fired`, `filtered`, `ping`, `duplicate`, `unsigned`, `stale`,
    /// `nudged`, `rate`, `queue_full`, `not_github`, `no_addresses` (GitHub's
    /// are not known yet), or `requested` (catching up asked GitHub for it
    /// again; status 0).
    pub outcome: String,
    #[serde(flatten)]
    pub about: DeliveryAbout,
}

/// One trigger's webhook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookRow {
    pub path: String,
    pub name: String,
    /// The URL's last part: 256 random bits, as base64url (43 characters).
    pub token: String,
    /// What GitHub signs deliveries with: 256 random bits, as base64url.
    pub secret: String,
    pub created_at: i64,
    /// The repository webhook `hooks github add` made: `owner/name` and
    /// GitHub's id for it.
    pub github: Option<(String, u64)>,
    /// The token or secret changed and that webhook was not told yet.
    pub github_pending: bool,
}

impl HookRow {
    /// `owner/name`, lowercase, when this is a repository's own webhook
    /// rather than a trigger's.
    pub fn repository(&self) -> Option<&str> {
        self.path
            .strip_prefix(REPOSITORY)
            .filter(|_| self.name == REPOSITORY_WEBHOOK)
    }

    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            path: row.get(0)?,
            name: row.get(1)?,
            token: row.get(2)?,
            secret: row.get(3)?,
            created_at: row.get(4)?,
            github: match (
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<i64>>(6)?,
            ) {
                (Some(repo), Some(id)) => u64::try_from(id).ok().map(|id| (repo, id)),
                _ => None,
            },
            github_pending: row.get(7)?,
        })
    }
}

/// 32 bytes from the system's random source, as base64url.
fn random() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| crate::Error::Random(error.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Whether the row `opened` of `agents` opened its pane, which was not seen
/// to close since and was opened by no later run. The row may be done: its
/// agent idles, or a later prompt's row follows it.
const OPENED: &str = "NOT opened.existing AND opened.pane != '' AND NOT opened.closed
     AND NOT EXISTS (SELECT 1 FROM agents AS later WHERE later.pane = opened.pane
         AND later.terminals = opened.terminals AND NOT later.existing
         AND later.run > opened.run)";

const COLUMNS: &str =
    "path, name, token, secret, created_at, github_repo, github_id, github_pending";

impl Store {
    /// The webhook of trigger `name` of the script at `path`, made the
    /// first time it is asked for.
    pub fn hook(&self, path: &str, name: &str, now: i64) -> Result<HookRow> {
        let find = || {
            self.connection
                .query_row(
                    &format!("SELECT {COLUMNS} FROM hooks WHERE path = ?1 AND name = ?2"),
                    params![path, name],
                    HookRow::read,
                )
                .optional()
        };
        if let Some(row) = find()? {
            return Ok(row);
        }
        self.connection.execute(
            "INSERT OR IGNORE INTO hooks (path, name, token, secret, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![path, name, random()?, random()?, now],
        )?;
        find()?.ok_or(crate::Error::Random(
            "the new webhook was not stored".into(),
        ))
    }

    /// The webhook of the repository `slug` itself, made the first time.
    pub fn repository_hook(&self, slug: &str, now: i64) -> Result<HookRow> {
        self.hook(
            &format!("{REPOSITORY}{}", slug.to_ascii_lowercase()),
            REPOSITORY_WEBHOOK,
            now,
        )
    }

    /// The webhook whose URL ends in `token`.
    #[cfg(unix)]
    pub fn hook_by_token(&self, token: &str) -> Result<Option<HookRow>> {
        Ok(self
            .connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM hooks WHERE token = ?1"),
                params![token],
                HookRow::read,
            )
            .optional()?)
    }

    /// When `name` last got a delivery it accepted (signed, when it asks for
    /// that), and its event.
    pub fn last_accepted(&self, path: &str, name: &str) -> Result<Option<(i64, String)>> {
        Ok(self
            .connection
            .query_row(
                "SELECT received_at, event FROM hook_deliveries
                 WHERE path = ?1 AND name = ?2 AND status IN (200, 202)
                 ORDER BY id DESC LIMIT 1",
                params![path, name],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    /// Every webhook made so far, by script and name.
    pub fn hooks(&self) -> Result<Vec<HookRow>> {
        let mut statement = self
            .connection
            .prepare(&format!("SELECT {COLUMNS} FROM hooks ORDER BY path, name"))?;
        let rows = statement.query_map([], HookRow::read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records a delivery `name` got, dropping those past what is kept.
    #[cfg(any(unix, test))]
    pub fn record_delivery(&self, path: &str, name: &str, row: &DeliveryRow) -> Result<()> {
        self.connection.execute(
            "INSERT INTO hook_deliveries
             (path, name, delivery, event, size, received_at, status, outcome,
              action, branch, missed, found)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                path,
                name,
                row.delivery,
                row.event,
                i64::try_from(row.size).unwrap_or(i64::MAX),
                row.received_at,
                row.status,
                row.outcome,
                row.about.action,
                row.about.branch,
                row.about.missed,
                row.about.found
            ],
        )?;
        self.connection.execute(
            &format!(
                "DELETE FROM hook_deliveries WHERE path = ?1 AND name = ?2 AND (received_at < ?3
                 OR ({REFUSED} AND id <= (SELECT id FROM hook_deliveries
                     WHERE path = ?1 AND name = ?2 AND {REFUSED}
                     ORDER BY id DESC LIMIT 1 OFFSET ?4))
                 OR (NOT {REFUSED} AND id <= (SELECT id FROM hook_deliveries
                     WHERE path = ?1 AND name = ?2 AND NOT {REFUSED}
                     ORDER BY id DESC LIMIT 1 OFFSET ?4)))"
            ),
            params![path, name, row.received_at - KEEP_SECONDS, KEEP],
        )?;
        Ok(())
    }

    /// Gives `name` a new token, and with `secret` a new secret, at once in
    /// place of the old. A repository webhook made for it is then pending
    /// until [`Self::set_hook_github`] says it was told.
    pub fn rotate_hook(&self, path: &str, name: &str, secret: bool) -> Result<HookRow> {
        let new_secret = if secret { Some(random()?) } else { None };
        self.connection
            .query_row(
                &format!(
                    "UPDATE hooks SET token = ?3, secret = COALESCE(?4, secret),
                     github_pending = github_id IS NOT NULL
                     WHERE path = ?1 AND name = ?2 RETURNING {COLUMNS}"
                ),
                params![path, name, random()?, new_secret],
                HookRow::read,
            )
            .optional()?
            .ok_or_else(|| crate::Error::NoHook(format!("{path} --trigger {name}")))
    }

    /// Records the repository webhook made for `name`, which has its
    /// current URL and secret, or that it is gone.
    pub fn set_hook_github(
        &self,
        path: &str,
        name: &str,
        github: Option<(&str, u64)>,
    ) -> Result<()> {
        let (repo, id) = match github {
            Some((repo, id)) => (Some(repo), i64::try_from(id).ok()),
            None => (None, None),
        };
        self.connection.execute(
            "UPDATE hooks SET github_repo = ?3, github_id = ?4, github_pending = 0
             WHERE path = ?1 AND name = ?2",
            params![path, name, repo, id],
        )?;
        Ok(())
    }

    /// Forgets the webhook of each of `recorded` on `slug` that is not among
    /// the `listed` ids, all GitHub has there: someone deleted it, maybe from
    /// another computer. `recorded` was read before GitHub was asked, so one
    /// made meanwhile stays. Returns the names of those forgotten.
    pub fn forget_deleted_hooks(
        &self,
        slug: &str,
        recorded: &[HookRow],
        listed: &[u64],
    ) -> Result<Vec<String>> {
        let mut forgotten = Vec::new();
        for row in recorded {
            let Some((repo, id)) = &row.github else {
                continue;
            };
            if !repo.eq_ignore_ascii_case(slug) || listed.contains(id) {
                continue;
            }
            let changed = self.connection.execute(
                "UPDATE hooks SET github_repo = NULL, github_id = NULL, github_pending = 0
                 WHERE path = ?1 AND name = ?2 AND github_id = ?3",
                params![row.path, row.name, i64::try_from(*id).ok()],
            )?;
            if changed > 0 {
                forgotten.push(row.name.clone());
            }
        }
        Ok(forgotten)
    }

    /// Whether `name` has any record of delivery `id`: it came, or catching
    /// up asked for it after `asked_since`. One refused as
    /// too many (429) or before GitHub's addresses were known (503), or asked
    /// for longer ago and still lost, may be asked for.
    #[cfg(unix)]
    pub fn delivery_known(
        &self,
        path: &str,
        name: &str,
        id: &str,
        asked_since: i64,
    ) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3 AND status NOT IN (429, 503)
             AND (outcome != 'requested' OR received_at > ?4))",
            params![path, name, id, asked_since],
            |row| row.get(0),
        )?)
    }

    /// Takes back that catching up asked for `id`, as GitHub was not asked.
    #[cfg(unix)]
    pub fn forget_requested(&self, path: &str, name: &str, id: &str) -> Result<()> {
        self.connection.execute(
            "DELETE FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3 AND outcome = 'requested'",
            params![path, name, id],
        )?;
        Ok(())
    }

    /// Whether catching up asked GitHub to deliver `id` again, so it comes late.
    #[cfg(unix)]
    pub fn delivery_requested(&self, path: &str, name: &str, id: &str) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3 AND outcome = 'requested')",
            params![path, name, id],
            |row| row.get(0),
        )?)
    }

    /// Whether `name` already ran delivery `id`.
    #[cfg(unix)]
    pub fn delivery_fired(&self, path: &str, name: &str, id: &str) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3 AND outcome = 'fired')",
            params![path, name, id],
            |row| row.get(0),
        )?)
    }

    /// The last `limit` deliveries of `name`, newest first, with at most
    /// [`SHOW_REFUSED`] it refused among them.
    pub fn deliveries(&self, path: &str, name: &str, limit: i64) -> Result<Vec<DeliveryRow>> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT delivery, event, size, received_at, status, outcome,
                 action, branch, missed, found FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND (NOT {REFUSED} OR id IN (
                 SELECT id FROM hook_deliveries WHERE path = ?1 AND name = ?2 AND {REFUSED}
                 ORDER BY id DESC LIMIT ?4))
             ORDER BY id DESC LIMIT ?3"
        ))?;
        let rows = statement.query_map(params![path, name, limit, SHOW_REFUSED], |row| {
            Ok(DeliveryRow {
                delivery: row.get(0)?,
                event: row.get(1)?,
                size: u64::try_from(row.get::<_, i64>(2)?).unwrap_or_default(),
                received_at: row.get(3)?,
                status: row.get(4)?,
                outcome: row.get(5)?,
                about: DeliveryAbout {
                    action: row.get(6)?,
                    branch: row.get(7)?,
                    missed: row.get(8)?,
                    found: row.get(9)?,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records the delivery `run` was started for.
    pub fn set_run_hook(&self, run: i64, hook: &RunHook) -> Result<()> {
        self.connection.execute(
            "UPDATE runs SET hook = ?2 WHERE id = ?1",
            params![run, serde_json::to_string(hook)?],
        )?;
        Ok(())
    }

    /// The runs of trigger `name` of the script at `path` started for a
    /// delivery that has an id, by that id.
    pub fn runs_by_delivery(&self, path: &str, name: &str) -> Result<HashMap<String, i64>> {
        let mut statement = self.connection.prepare(
            "SELECT json_extract(hook, '$.delivery'), id FROM runs
             WHERE path = ?1 AND trigger_name = ?2 AND hook IS NOT NULL
             ORDER BY id DESC LIMIT ?3",
        )?;
        let rows = statement.query_map(params![path, name, KEEP], |row| {
            Ok((row.get::<_, Option<String>>(0)?, row.get(1)?))
        })?;
        let mut runs = HashMap::new();
        for row in rows {
            if let (Some(delivery), run) = row? {
                runs.entry(delivery).or_insert(run);
            }
        }
        Ok(runs)
    }

    /// Up to `limit` agents, newest first, in chats webhooks opened that are
    /// done but not seen to close, which nothing else looks at any more.
    /// Those before `before`, a run and a position in it, so that a caller
    /// reaches every one in turn.
    pub fn idle_webhook_chats(
        &self,
        before: Option<(i64, u32)>,
        limit: usize,
    ) -> Result<Vec<AgentRow>> {
        let (run, position) = before.unwrap_or((i64::MAX, 0));
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {} FROM runs INDEXED BY runs_by_webhook
             CROSS JOIN agents AS opened ON opened.run = runs.id
             WHERE runs.hook IS NOT NULL AND opened.done_at IS NOT NULL AND {OPENED}
                 AND runs.id <= ?1 AND (runs.id < ?1 OR opened.position < ?2)
             ORDER BY runs.id DESC, opened.position DESC LIMIT ?3",
            super::rows::AGENT_COLUMNS
                .split(", ")
                .map(|column| format!("opened.{}", column.trim()))
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        let rows = statement.query_map(params![run, position, limit], AgentRow::read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records that the pane of the agent at `position` of `run` closed, so
    /// its id may come to name another.
    pub fn close_agent(&self, run: i64, position: u32) -> Result<()> {
        self.connection.execute(
            "UPDATE agents SET closed = 1 WHERE run = ?1 AND position = ?2",
            params![run, position],
        )?;
        Ok(())
    }

    /// The panes `run` opened an agent in that still hold it. Not one it only
    /// prompted (`reuse = true`, a fixed destination), which exists for
    /// something else, nor one whose agent ended: Herdr may give its id to
    /// another pane.
    pub fn opened_panes(&self, run: i64) -> Result<Vec<String>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT DISTINCT opened.pane FROM agents AS opened
             WHERE opened.run = ?1 AND {OPENED} ORDER BY opened.position"
        ))?;
        let rows = statement.query_map(params![run], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The newest runs a webhook started that opened a chat still there
    /// ([`Self::opened_panes`]), among those before run `before`. Every
    /// status asks, so it reads only runs a webhook started: SQLite would
    /// walk the whole history by itself.
    pub fn webhook_chats(&self, before: i64, limit: usize) -> Result<Vec<RunRow>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.connection.prepare(&format!(
            "SELECT {} FROM runs INDEXED BY runs_by_webhook WHERE hook IS NOT NULL AND id < ?1
             AND EXISTS (SELECT 1 FROM agents AS opened WHERE opened.run = runs.id AND {OPENED})
             ORDER BY id DESC LIMIT ?2",
            super::rows::RUN_COLUMNS
        ))?;
        let rows = statement.query_map(params![before, limit], RunRow::read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Forgets a webhook, so its URL stops working for good; the trigger
    /// gets a new one the next time the daemon reads the script.
    pub fn forget_hook(&self, path: &str, name: &str) -> Result<bool> {
        self.connection.execute(
            "DELETE FROM hook_deliveries WHERE path = ?1 AND name = ?2",
            params![path, name],
        )?;
        Ok(self.connection.execute(
            "DELETE FROM hooks WHERE path = ?1 AND name = ?2",
            params![path, name],
        )? > 0)
    }
}
