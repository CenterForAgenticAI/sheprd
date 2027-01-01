//! A private complement to the agent-specific importers. A native chat
//! always has a protocol Agent, even if it has no terminal integration or
//! the provider has no readable log format. Never journal this table.
use super::{MAX_LIMIT, Store, search::fts_query};
use crate::{Event, EventKind, Result, redact::Redactor};
use rusqlite::{OptionalExtension, params};
use sheprd_chat_protocol::{Agent, EntryKind, Transcript, continuation, restore, thread};
use std::path::{Path, PathBuf};

/// Match the spelling of imported sessions at the join boundary only.
pub(super) fn key(agent: Agent) -> &'static str {
    match agent {
        Agent::Antigravity => "agy",
        _ => agent.name(),
    }
}

fn agent_for_key(name: &str) -> Option<Agent> {
    Agent::ALL.iter().copied().find(|&agent| key(agent) == name)
}

const MAX_TEXT: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChatClose {
    pub agent: Agent,
    pub session: String,
    cwd: Option<String>,
    title: Option<String>,
    messages: Vec<Event>,
    omitted: bool,
}

impl ChatClose {
    /// Bound the copy on the close path. Redaction and indexing run on a worker.
    pub fn capture(t: &Transcript) -> Option<Self> {
        let info = t.session.as_ref()?;
        if t.read_only || !restore::session_id_is_plain(&info.id) {
            return None;
        }
        let agent = t
            .harnesses
            .as_ref()
            .and_then(|h| h.current)
            .or_else(|| t.thread.as_ref()?.current().map(|s| s.agent))
            .or_else(|| t.agent.parse().ok())
            .or_else(|| {
                Agent::ALL
                    .iter()
                    .copied()
                    .find(|a| a.display_name() == t.agent)
            })?;
        // A kept thread's live snapshot has no replay markers. Its title
        // can also be derived from a reconstructed prompt. Leave both to
        // the importer and record just the close until it runs.
        let (title, entries) = match &t.thread {
            Some(_) => (None, &[][..]),
            None => (info.title.as_deref(), t.entries.as_slice()),
        };
        let mut chat = Self::from_entries(agent, &info.id, info.cwd.as_deref(), title, entries);
        chat.omitted |= t.truncated || (t.thread.is_some() && !t.entries.is_empty());
        Some(chat)
    }

    pub(crate) fn mark_omitted(&mut self) {
        self.omitted = true;
    }

    pub(crate) fn from_entries(
        agent: Agent,
        session: &str,
        cwd: Option<&str>,
        title: Option<&str>,
        entries: &[sheprd_chat_protocol::Entry],
    ) -> Self {
        let mut messages = Vec::new();
        let mut left = MAX_TEXT;
        let mut omitted = entries.len() > MAX_LIMIT;
        for entry in entries.iter().rev().take(MAX_LIMIT) {
            let (kind, text) = match &entry.kind {
                EntryKind::User {
                    text,
                    files,
                    guest: None,
                    ..
                } => {
                    omitted |= *files > 0;
                    let Some(prompt) = continuation::prompt_text(text, *files) else {
                        continue;
                    };
                    (EventKind::User, prompt)
                }
                EntryKind::Agent { text } => (EventKind::Agent, text.as_str()),
                EntryKind::User { .. } => {
                    omitted = true;
                    continue;
                }
                _ => continue,
            };
            if text.len() > left {
                omitted = true;
                continue;
            }
            left -= text.len();
            messages.push(Event {
                seq: entry.id.0 as i64,
                at: None,
                kind,
                tool: None,
                text: text.to_owned(),
            });
        }
        messages.reverse();
        Self {
            agent,
            session: session.to_owned(),
            cwd: cwd.map(str::to_owned),
            title: title.map(thread::title).filter(|t| !t.is_empty()),
            messages,
            omitted,
        }
    }

    /// Only user-visible text is searchable. Keep the same redaction policy
    /// as imported sessions, before the first byte reaches SQLite.
    pub fn prepare(mut self, redact: &Redactor, at: i64) -> PreparedChat {
        for event in &mut self.messages {
            event.text = redact.redact(&event.text);
        }
        let title = self.title.map(|s| redact.redact(&s)).or_else(|| {
            self.messages
                .iter()
                .find(|m| m.kind == EventKind::User)
                .map(|m| thread::title(&m.text))
        });
        let chat = SavedChat::new(
            self.agent,
            self.session,
            self.cwd.unwrap_or_default(),
            title,
            at,
        );
        PreparedChat {
            chat,
            messages: self.messages,
            omitted: self.omitted,
            at,
        }
    }
}

pub struct PreparedChat {
    chat: SavedChat,
    messages: Vec<Event>,
    omitted: bool,
    at: i64,
}

impl PreparedChat {
    pub fn close(self, store: &mut Store) -> Result<()> {
        self.write(store, None)
    }

    pub(crate) fn write(
        self,
        store: &mut Store,
        source: Option<(thread::ThreadId, &str)>,
    ) -> Result<()> {
        let tx = store.connection.transaction()?;
        if let Some((id, revision)) = source {
            // Advance the per-thread cursor in the same transaction as the
            // index. Several threads may refer to one provider session.
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS saved_chat_imports (
                    thread_id TEXT PRIMARY KEY, revision TEXT NOT NULL
                )",
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO saved_chat_imports(thread_id,revision) VALUES (?1,?2)",
                params![id.to_string(), revision],
            )?;
        } else {
            super::closed::record(&tx, self.chat.agent, &self.chat.session, self.at)?;
        }
        if in_scope(&self.chat.cwd, None) {
            Store::save_chat(&tx, &self.chat, &self.messages, self.omitted)?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// A saved Sheprd conversation independent of any provider's log format.
pub struct SavedChat {
    pub id: String,
    pub agent: Agent,
    pub session: String,
    pub cwd: String,
    pub title: Option<String>,
    pub updated_at: Option<i64>,
    pub branch: Option<String>,
    pub messages: i64,
    pub snippet: Option<String>,
    pub closed_at: Option<i64>,
}

// Older unscoped ids may refer to unverified replay text. Never reuse
// those rows, even when a later close has a newer timestamp than the file.
fn saved_id(agent: Agent, session: &str, cwd: &str) -> String {
    let scope = uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, cwd.as_bytes());
    format!("chat:{}@{scope}:{session}", agent.name())
}

impl SavedChat {
    pub fn imported(s: &crate::Session, host: &str, folders: Option<&[PathBuf]>) -> Option<Self> {
        let cwd = s.cwd.as_deref()?;
        if s.host_id != host
            || !restore::session_id_is_plain(&s.native_id)
            || !in_scope(cwd, folders)
        {
            return None;
        }
        Some(Self {
            id: s.id.clone(),
            agent: agent_for_key(s.agent.name())?,
            session: s.native_id.clone(),
            cwd: cwd.to_owned(),
            title: s.title.clone(),
            updated_at: s.updated_at,
            branch: s.branch.clone(),
            messages: s.messages,
            snippet: None,
            closed_at: None,
        })
    }

    fn new(
        agent: Agent,
        session: String,
        cwd: String,
        title: Option<String>,
        updated_at: i64,
    ) -> Self {
        Self {
            id: saved_id(agent, &session, &cwd),
            agent,
            session,
            cwd,
            title,
            updated_at: Some(updated_at),
            branch: None,
            messages: 0,
            snippet: None,
            closed_at: None,
        }
    }
}

impl Store {
    fn save_chat(
        tx: &rusqlite::Transaction<'_>,
        chat: &SavedChat,
        messages: &[Event],
        omitted: bool,
    ) -> Result<()> {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS saved_chats (
                id TEXT PRIMARY KEY, agent TEXT NOT NULL, native_id TEXT NOT NULL,
                cwd TEXT NOT NULL, title TEXT, updated_ms INTEGER NOT NULL,
                count INTEGER NOT NULL, events TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS saved_chats_updated ON saved_chats(updated_ms);
             CREATE INDEX IF NOT EXISTS saved_chats_native ON saved_chats(native_id);
             CREATE VIRTUAL TABLE IF NOT EXISTS saved_chat_text USING fts5(body);",
        )?;
        // Closing can race the scan. An empty close must neither advance
        // a transcript's timestamp nor block its earlier, on-disk messages.
        let row: Option<i64> = tx
            .query_row(
                "INSERT INTO saved_chats VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET title=coalesce(excluded.title,title),
                updated_ms=excluded.updated_ms,
                count=excluded.count, events=excluded.events
             WHERE excluded.cwd = cwd AND (
                (count = 0 AND excluded.count > 0) OR
                (excluded.updated_ms >= updated_ms AND (count = 0 OR excluded.count > 0))
             ) RETURNING rowid",
                params![
                    chat.id,
                    key(chat.agent),
                    chat.session,
                    chat.cwd,
                    chat.title,
                    chat.updated_at,
                    messages.len() as i64,
                    serde_json::to_string(&(messages, omitted)).map_err(crate::Error::State)?
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(row) = row
            && !messages.is_empty()
        {
            let body = messages
                .iter()
                .map(|m| m.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            tx.execute(
                "INSERT OR REPLACE INTO saved_chat_text(rowid, body) VALUES (?1, ?2)",
                params![row, body],
            )?;
        }
        Ok(())
    }

    pub(crate) fn imported_thread(&self, id: thread::ThreadId, revision: &str) -> Result<bool> {
        if !self.has_chat_table("saved_chat_imports")? {
            return Ok(false);
        }
        let mut stmt = self.connection.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM saved_chat_imports WHERE thread_id=?1 AND revision=?2)",
        )?;
        Ok(stmt.query_row(params![id.to_string(), revision], |r| r.get(0))?)
    }

    fn has_chat_table(&self, table: &str) -> Result<bool> {
        let mut stmt = self.connection.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        )?;
        Ok(stmt.query_row([table], |r| r.get(0))?)
    }

    fn saved_messages(&self, id: &str) -> Result<(Vec<Event>, bool)> {
        let json: String =
            self.connection
                .query_row("SELECT events FROM saved_chats WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
        serde_json::from_str(&json).map_err(crate::Error::State)
    }

    /// Apply scope before the limit, including during a search. The caller
    /// merges these rows with imported sessions by provider and native ID.
    fn saved_chats(
        &self,
        folders: Option<&[PathBuf]>,
        query: &str,
        named: Option<&str>,
        closed: bool,
        limit: usize,
    ) -> Result<Vec<SavedChat>> {
        if !self.has_chat_table("saved_chats")? {
            return Ok(Vec::new());
        }
        if closed && !self.has_closes()? {
            return Ok(Vec::new());
        }
        let join = if closed {
            "JOIN recent_chat_closes c ON c.agent=s.agent AND c.native_id=s.native_id"
        } else {
            ""
        };
        let time = if closed { "c.closed_ms" } else { "NULL" };
        // Compute matching IDs once, then fetch excerpts only for the hits
        // in scope. Avoid one full-text query per session on each keystroke.
        let mut stmt = self.connection.prepare_cached(&format!(
            "SELECT s.agent, s.native_id, s.cwd, s.title, s.updated_ms, s.count, {time}, s.rowid,
                CASE WHEN ?2 IS NULL THEN 0 ELSE s.rowid IN (
                    SELECT rowid FROM saved_chat_text WHERE saved_chat_text MATCH ?2
                ) END, s.id
             FROM saved_chats s {join}
             WHERE (?1 IS NULL OR s.native_id=?1)
             ORDER BY {time} DESC, s.updated_ms DESC, s.rowid DESC"
        ))?;
        let mut search = self.connection.prepare_cached(
            "SELECT snippet(saved_chat_text, 0, '', '', '…', 22) FROM saved_chat_text
             WHERE rowid=?1 AND saved_chat_text MATCH ?2",
        )?;
        let needle = query.trim().to_lowercase();
        let fts = fts_query(&needle);
        let mut rows = stmt.query(params![named, fts])?;
        let mut out = Vec::new();
        let mut text_hits = Vec::new();
        let limit = limit.clamp(1, MAX_LIMIT);
        while let Some(row) = rows.next()? {
            let provider: String = row.get(0)?;
            let Some(agent) = agent_for_key(&provider) else {
                continue;
            };
            let session: String = row.get(1)?;
            let cwd: String = row.get(2)?;
            if !restore::session_id_is_plain(&session) || !in_scope(&cwd, folders) {
                continue;
            }
            let mut chat = SavedChat::new(agent, session, cwd, row.get(3)?, row.get(4)?);
            // Only read the scoped index built with replay markers.
            if row.get::<_, String>(9)? != chat.id {
                continue;
            }
            if !needle.is_empty()
                && ![
                    chat.title.as_deref().unwrap_or_default(),
                    &chat.session,
                    &chat.cwd,
                    agent.name(),
                    agent.display_name(),
                ]
                .iter()
                .any(|s| s.to_lowercase().contains(&needle))
            {
                let Some(fts) = &fts else { continue };
                if (!closed && text_hits.len() >= limit) || !row.get::<_, bool>(8)? {
                    continue;
                }
                chat.snippet = search
                    .query_row(params![row.get::<_, i64>(7)?, fts], |r| r.get(0))
                    .optional()?;
                if chat.snippet.is_none() {
                    continue;
                }
            }
            chat.messages = row.get(5)?;
            chat.closed_at = row.get(6)?;
            if !closed && chat.snippet.is_some() {
                text_hits.push(chat);
                continue;
            }
            out.push(chat);
            if out.len() >= limit {
                break;
            }
        }
        out.extend(text_hits.into_iter().take(limit.saturating_sub(out.len())));
        Ok(out)
    }
}

fn in_scope(cwd: &str, folders: Option<&[PathBuf]>) -> bool {
    let cwd = Path::new(cwd);
    cwd.is_absolute()
        && !cwd
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        && folders.is_none_or(|roots| roots.iter().any(|p| cwd.starts_with(p)))
}

impl Store {
    /// Combine locally kept chats and provider logs, preferring the more
    /// complete imported log when both identify the same session.
    pub fn conversations(
        &self,
        folders: Option<&[PathBuf]>,
        query: &str,
        named: Option<&str>,
        closed: bool,
        limit: usize,
    ) -> Result<Vec<SavedChat>> {
        let mut rows = Vec::new();
        if let Some(host) = self.local_host_id()? {
            let imported = |s: &crate::Session| SavedChat::imported(s, &host, folders);
            let include = |s: &crate::Session| imported(s).is_some();
            if closed {
                for (hit, at) in self.recently_closed(query, include)? {
                    if let Some(mut chat) = imported(&hit.session) {
                        chat.snippet = hit.snippet;
                        chat.closed_at = Some(at);
                        rows.push(chat);
                    }
                }
            } else if let Some(id) = named {
                rows.extend(self.sessions_named(&host, id)?.iter().filter_map(imported));
            } else if query.is_empty()
                && limit == MAX_LIMIT
                && let Some(roots) = folders
            {
                let paths: Vec<_> = roots.iter().filter_map(|p| p.to_str()).collect();
                rows.extend(
                    self.sessions_under(&host, &paths, limit)?
                        .iter()
                        .filter_map(imported),
                );
            } else {
                for hit in self.chat_history(&host, query, limit, include)? {
                    if let Some(mut chat) = imported(&hit.session) {
                        chat.snippet = hit.snippet;
                        rows.push(chat);
                    }
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        for row in &rows {
            seen.insert((row.agent, row.session.clone()));
        }
        for row in self.saved_chats(folders, query, named, closed, limit)? {
            if seen.insert((row.agent, row.session.clone())) {
                rows.push(row);
            }
        }
        rows.sort_by_key(|row| {
            (
                !closed && row.snippet.is_some(),
                std::cmp::Reverse(row.closed_at.or(row.updated_at)),
            )
        });
        rows.truncate(limit.clamp(1, MAX_LIMIT));
        Ok(rows)
    }

    /// Resolve only a row that still belongs to this computer and project.
    pub fn conversation(&self, id: &str, roots: &[PathBuf]) -> Result<Option<SavedChat>> {
        if let Some(session) = id
            .strip_prefix("chat:")
            .and_then(|id| id.split_once(':'))
            .map(|(_, id)| id)
        {
            return Ok(self
                .saved_chats(Some(roots), "", Some(session), false, MAX_LIMIT)?
                .into_iter()
                .find(|row| row.id == id));
        }
        let Some(host) = self.local_host_id()? else {
            return Ok(None);
        };
        Ok(self
            .session(id)?
            .and_then(|s| SavedChat::imported(&s, &host, Some(roots))))
    }

    pub fn conversation_messages(&self, chat: &SavedChat) -> Result<(Vec<Event>, bool)> {
        if chat.id.starts_with("chat:") {
            if chat.id != saved_id(chat.agent, &chat.session, &chat.cwd) {
                return Ok((Vec::new(), true));
            }
            return self.saved_messages(&chat.id);
        }
        self.recent_messages(&chat.id)
    }
}

#[cfg(test)]
mod tests;
