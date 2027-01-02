//! A bounded, local record of actual closes. Keep only the provider id and
//! timestamp. The transcript may arrive in the index after the tab is gone.
//! This optional table is never included in the replication journal.
use super::{COLUMNS, MAX_LIMIT, SessionMatch, Store, session};
use crate::{Result, Session};
use rusqlite::params;
use sheprd_chat_protocol::Agent;
use std::collections::{HashMap, HashSet};

const KEEP: usize = 256;

impl Store {
    pub(super) fn has_closes(&self) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='recent_chat_closes')",
            [], |row| row.get(0),
        )?)
    }

    /// A second window or a slower worker must not move a close backwards.
    #[cfg(test)]
    pub(crate) fn record_chat_close(
        &mut self,
        agent: Agent,
        native_id: &str,
        at: i64,
    ) -> Result<()> {
        let tx = self.connection.transaction()?;
        record(&tx, agent, native_id, at)?;
        tx.commit()?;
        Ok(())
    }

    /// The most recent close of each local conversation, newest close first.
    /// Leave the session's actual last-message time untouched.
    pub fn recently_closed(
        &self,
        query: &str,
        include: impl Fn(&Session) -> bool,
    ) -> Result<Vec<(SessionMatch, i64)>> {
        let Some(host) = self.local_host_id()? else {
            return Ok(Vec::new());
        };
        if !self.has_closes()? {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS}, c.closed_ms FROM recent_chat_closes c
             JOIN sessions s ON s.agent = c.agent AND s.native_id = c.native_id
             JOIN hosts h ON h.host_id = s.host_id
             WHERE s.host_id = ?1
             ORDER BY c.closed_ms DESC, c.rowid DESC, s.updated_at DESC, s.session_id"
        ))?;
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        let mut matches = statement.query([&host])?;
        while let Some(row) = matches.next()? {
            if let Some(session) = session(row)?
                && include(&session)
                && seen.insert((session.agent.name(), session.native_id.clone()))
            {
                rows.push((
                    SessionMatch {
                        session,
                        snippet: None,
                    },
                    row.get(20)?,
                ));
            }
        }
        if !rows.is_empty() && !query.trim().is_empty() {
            // Restrict before limiting, then return matches in close order
            // even when metadata and full-text hits have different rank.
            let ids: HashSet<_> = rows
                .iter()
                .map(|(hit, _)| hit.session.id.as_str())
                .collect();
            let mut snippets: HashMap<_, _> = self
                .chat_history(&host, query, MAX_LIMIT, |s| ids.contains(s.id.as_str()))?
                .into_iter()
                .map(|hit| (hit.session.id, hit.snippet))
                .collect();
            rows.retain_mut(|(hit, _)| {
                let Some(snippet) = snippets.remove(&hit.session.id) else {
                    return false;
                };
                hit.snippet = snippet;
                true
            });
        }
        Ok(rows)
    }
}

pub(super) fn record(
    tx: &rusqlite::Transaction<'_>,
    agent: Agent,
    native_id: &str,
    at: i64,
) -> Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS recent_chat_closes (
                agent TEXT NOT NULL, native_id TEXT NOT NULL, closed_ms INTEGER NOT NULL,
                PRIMARY KEY(agent, native_id)
            )",
    )?;
    tx.execute(
            "INSERT INTO recent_chat_closes VALUES (?1, ?2, ?3)
             ON CONFLICT(agent, native_id) DO UPDATE SET closed_ms = MAX(closed_ms, excluded.closed_ms)",
            params![super::chats::key(agent), native_id, at],
        )?;
    tx.execute(
            "DELETE FROM recent_chat_closes WHERE rowid IN (
                SELECT rowid FROM recent_chat_closes ORDER BY closed_ms DESC, rowid DESC LIMIT -1 OFFSET ?1
            )", [KEEP as i64],
        )?;
    Ok(())
}
