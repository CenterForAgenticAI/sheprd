//! Daily activity by session. One row per session per UTC day makes
//! distinct session counts additive and keeps host and agent changes live.
use crate::{Activity, Result, Store};
use rusqlite::{Connection, Transaction, params};
use sheprd_client::herdr::AgentKind;

pub(super) fn installed(db: &Connection) -> rusqlite::Result<bool> {
    db.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='activity_days')",
    )?
    .query_row([], |row| row.get(0))
}

// The same immediate transaction publishes the table, backfill and triggers.
// Older writers also maintain it: like the FTS index, events are appended
// or deleted (including session cascades), never edited in place.
pub(super) fn install(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    if installed(tx)? {
        return Ok(());
    }
    tx.execute_batch(INSTALL)
}

// Stream the covering time index into the primary key. GROUP BY would buffer
// the entire message history in memory on the first open.
const INSTALL: &str = "
CREATE TABLE activity_days (
    day INTEGER NOT NULL,
    session_id TEXT NOT NULL,
    messages INTEGER NOT NULL,
    PRIMARY KEY(day, session_id)
) WITHOUT ROWID;
INSERT INTO activity_days(day, session_id, messages)
    SELECT at / 86400000, session_id, 1 FROM events
    WHERE at >= 0 AND kind IN ('user', 'agent')
    ON CONFLICT(day, session_id) DO UPDATE SET messages = messages + 1;
CREATE TRIGGER activity_insert AFTER INSERT ON events
WHEN new.at >= 0 AND new.kind IN ('user', 'agent') BEGIN
    INSERT INTO activity_days(day, session_id, messages)
        VALUES (new.at / 86400000, new.session_id, 1)
        ON CONFLICT(day, session_id) DO UPDATE SET messages = messages + 1;
END;
CREATE TRIGGER activity_delete AFTER DELETE ON events
WHEN old.at >= 0 AND old.kind IN ('user', 'agent') BEGIN
    UPDATE activity_days SET messages = messages - 1
        WHERE day = old.at / 86400000 AND session_id = old.session_id;
    DELETE FROM activity_days
        WHERE day = old.at / 86400000 AND session_id = old.session_id AND messages = 0;
END;
";

// Probe the time index for excluded messages on the two boundary days.
// Usually today's total is already exact. UNION deduplicates the two ends
// of a same-day interval. Only clipped days need a bounded event scan.
const DAILY: &str = "
WITH clipped(day) AS (
    SELECT ?1 / 86400000 WHERE EXISTS (
        SELECT 1 FROM events WHERE at >= (?1 / 86400000) * 86400000 AND at < ?1
            AND kind IN ('user', 'agent'))
    UNION
    SELECT ?2 / 86400000 WHERE EXISTS (
        SELECT 1 FROM events WHERE at > ?2 AND at < (?2 / 86400000 + 1) * 86400000
            AND kind IN ('user', 'agent'))
), totals(day, session_id, messages) AS (
    SELECT day, session_id, messages FROM activity_days
    WHERE day BETWEEN ?1 / 86400000 AND ?2 / 86400000
      AND day NOT IN (SELECT day FROM clipped)
    UNION ALL
    SELECT c.day, e.session_id, count(*) FROM clipped c CROSS JOIN events e
    WHERE e.at BETWEEN max(?1, c.day * 86400000) AND min(?2, (c.day + 1) * 86400000 - 1)
      AND e.kind IN ('user', 'agent')
    GROUP BY c.day, e.session_id
)
SELECT date(t.day * 86400, 'unixepoch'), s.agent, count(*), sum(t.messages)
FROM totals t JOIN sessions s USING (session_id)
WHERE ?3 IS NULL OR s.host_id IN (SELECT value FROM json_each(?3))
GROUP BY t.day, s.agent ORDER BY t.day, s.agent";

const RAW: &str = "SELECT date(e.at / 1000, 'unixepoch') AS day, s.agent,
       count(DISTINCT e.session_id), count(*)
FROM events e JOIN sessions s USING (session_id)
WHERE e.at >= ?1 AND e.at <= ?2 AND e.kind IN ('user', 'agent')
  AND (?3 IS NULL OR s.host_id IN (SELECT value FROM json_each(?3)))
GROUP BY day, s.agent ORDER BY day, s.agent";

impl Store {
    /// Sessions and messages per UTC day and agent since `since` (Unix
    /// milliseconds), oldest day first.
    pub fn activity(&self, since: i64) -> Result<Vec<Activity>> {
        self.activity_for(since, i64::MAX, None)
    }

    /// Daily totals over a bounded interval and optional source-host set.
    /// `None` includes every host; an empty set deliberately includes none.
    pub fn activity_for(
        &self,
        since: i64,
        until: i64,
        hosts: Option<&[&str]>,
    ) -> Result<Vec<Activity>> {
        if since > until || hosts.is_some_and(<[_]>::is_empty) {
            return Ok(Vec::new());
        }
        // A read-only connection may be the first to open a pre-rollup
        // database. Keep SQLite's original timestamp semantics before 1970.
        let sql = if since >= 0 && installed(&self.connection)? {
            DAILY
        } else {
            RAW
        };
        self.query_activity(sql, since, until, hosts)
    }

    fn query_activity(
        &self,
        sql: &str,
        since: i64,
        until: i64,
        hosts: Option<&[&str]>,
    ) -> Result<Vec<Activity>> {
        let hosts = hosts.map(|hosts| serde_json::json!(hosts).to_string());
        let mut statement = self.connection.prepare_cached(sql)?;
        let rows = statement.query_map(params![since, until, hosts], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
                row.get(3)?,
            ))
        })?;
        let mut activity = Vec::new();
        for row in rows {
            let (day, agent, sessions, messages) = row?;
            if let Some(agent) = AgentKind::parse(&agent) {
                activity.push(Activity {
                    day,
                    agent,
                    sessions,
                    messages,
                });
            }
        }
        Ok(activity)
    }
}

#[cfg(test)]
mod tests;
