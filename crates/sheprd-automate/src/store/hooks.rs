//! Each `on_webhook` trigger's URL token and signing secret, by script path
//! and trigger name. They outlive edits and restarts, so the URL and secret
//! registered with GitHub keep working; a renamed trigger gets new ones.
//! Beside them, each hook's delivery log: what came and what became of it,
//! never a body or a header, for the last [`KEEP`] deliveries or
//! [`KEEP_SECONDS`], whichever is less. It also keeps a redelivery from
//! running twice across daemon restarts.

use super::Store;
use crate::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rusqlite::{OptionalExtension, params};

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

/// Deliveries kept per hook.
pub const KEEP: i64 = 100;
/// How long a delivery is kept.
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
    /// `rate`, `queue_full`, `not_github`, or `requested` (catching up asked
    /// GitHub for it again; status 0).
    pub outcome: String,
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
}

impl HookRow {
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
        })
    }
}

/// 32 bytes from the system's random source, as base64url.
fn random() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| crate::Error::Random(error.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

const COLUMNS: &str = "path, name, token, secret, created_at, github_repo, github_id";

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

    /// Every webhook made so far, by script and name.
    pub fn hooks(&self) -> Result<Vec<HookRow>> {
        let mut statement = self
            .connection
            .prepare(&format!("SELECT {COLUMNS} FROM hooks ORDER BY path, name"))?;
        let rows = statement.query_map([], HookRow::read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records a delivery `name` got, dropping those past what is kept.
    pub fn record_delivery(&self, path: &str, name: &str, row: &DeliveryRow) -> Result<()> {
        self.connection.execute(
            "INSERT INTO hook_deliveries
             (path, name, delivery, event, size, received_at, status, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                path,
                name,
                row.delivery,
                row.event,
                i64::try_from(row.size).unwrap_or(i64::MAX),
                row.received_at,
                row.status,
                row.outcome
            ],
        )?;
        self.connection.execute(
            "DELETE FROM hook_deliveries WHERE path = ?1 AND name = ?2 AND (received_at < ?3
             OR id <= (SELECT id FROM hook_deliveries WHERE path = ?1 AND name = ?2
                       ORDER BY id DESC LIMIT 1 OFFSET ?4))",
            params![path, name, row.received_at - KEEP_SECONDS, KEEP],
        )?;
        Ok(())
    }

    /// Records the repository webhook made for `name`, or that it is gone.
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
            "UPDATE hooks SET github_repo = ?3, github_id = ?4 WHERE path = ?1 AND name = ?2",
            params![path, name, repo, id],
        )?;
        Ok(())
    }

    /// Whether `name` has any record of delivery `id`: it came, or catching
    /// up already asked for it.
    pub fn delivery_known(&self, path: &str, name: &str, id: &str) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3)",
            params![path, name, id],
            |row| row.get(0),
        )?)
    }

    /// Whether catching up asked GitHub to deliver `id` again, so it comes late.
    pub fn delivery_requested(&self, path: &str, name: &str, id: &str) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3 AND outcome = 'requested')",
            params![path, name, id],
            |row| row.get(0),
        )?)
    }

    /// Whether `name` already ran delivery `id`.
    pub fn delivery_fired(&self, path: &str, name: &str, id: &str) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 AND delivery = ?3 AND outcome = 'fired')",
            params![path, name, id],
            |row| row.get(0),
        )?)
    }

    /// The last `limit` deliveries of `name`, newest first.
    pub fn deliveries(&self, path: &str, name: &str, limit: i64) -> Result<Vec<DeliveryRow>> {
        let mut statement = self.connection.prepare(
            "SELECT delivery, event, size, received_at, status, outcome FROM hook_deliveries
             WHERE path = ?1 AND name = ?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let rows = statement.query_map(params![path, name, limit], |row| {
            Ok(DeliveryRow {
                delivery: row.get(0)?,
                event: row.get(1)?,
                size: u64::try_from(row.get::<_, i64>(2)?).unwrap_or_default(),
                received_at: row.get(3)?,
                status: row.get(4)?,
                outcome: row.get(5)?,
            })
        })?;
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
