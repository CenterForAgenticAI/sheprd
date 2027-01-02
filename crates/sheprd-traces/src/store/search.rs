//! Searching indexed trace sessions across metadata and full-text events.
use super::{COLUMNS, MAX_LIMIT, Store, session};
use crate::{Result, Session};
use rusqlite::{params, types::ValueRef};
use std::collections::HashSet;

/// Most FTS5 query tokens kept from a user query, bounding index work.
const MAX_FTS_TOKENS: usize = 8;

/// Parameters for [`Store::search_sessions`].
#[derive(Clone, Debug)]
pub struct SearchQuery<'a> {
    /// Free-text query matched against session metadata and `events_fts`.
    pub query: &'a str,
    /// Restrict to these host IDs; `None` searches every host, `Some(&[])`
    /// matches nothing.
    pub hosts: Option<&'a [&'a str]>,
    /// Maximum sessions returned, clamped to `1..=MAX_LIMIT`.
    pub limit: usize,
}

/// One session matched by [`Store::search_sessions`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionMatch {
    pub session: Session,
    /// Matched event text when found via `events_fts` rather than metadata.
    pub snippet: Option<String>,
}

impl Store {
    /// Searches sessions by metadata (`title`, `cwd`, `branch`, `model`, host
    /// label, `agent`) using Unicode case-insensitive substring matching and
    /// full-text event content (`events_fts`), returning metadata matches first
    /// and then full-text matches, newest first and deduplicated by session ID.
    pub fn search_sessions(&self, query: &SearchQuery<'_>) -> Result<Vec<SessionMatch>> {
        self.search(query, false, |_| true)
    }

    /// Read a host's chat history, including sessions outside its recent snapshot.
    /// Only prompts and replies contribute text matches. Apply the caller's
    /// project and provider constraints before counting a result.
    pub fn chat_history(
        &self,
        host: &str,
        query: &str,
        limit: usize,
        include: impl Fn(&Session) -> bool,
    ) -> Result<Vec<SessionMatch>> {
        self.search(
            &SearchQuery {
                query,
                hosts: Some(&[host]),
                limit,
            },
            true,
            include,
        )
    }

    fn search(
        &self,
        query: &SearchQuery<'_>,
        history: bool,
        include: impl Fn(&Session) -> bool,
    ) -> Result<Vec<SessionMatch>> {
        let trimmed = query.query.trim();
        if !history && trimmed.is_empty() {
            return Ok(Vec::new());
        }
        if matches!(query.hosts, Some(&[])) {
            return Ok(Vec::new());
        }
        let limit = query.limit.clamp(1, MAX_LIMIT);
        let hosts_json = query
            .hosts
            .map(serde_json::to_string)
            .transpose()
            .map_err(crate::Error::State)?;
        let mut results = Vec::new();
        let mut seen = HashSet::new();

        // Phase 1: Unicode case-insensitive session metadata match, agreeing
        // with the sidebar's in-memory `find` matcher (e.g. `Équipe` / `équipe`).
        // Streams rows one at a time with borrowed `ValueRef` slices (no per-row
        // heap allocation for misses) and stops as soon as `limit` matches are
        // collected, so older sessions in large histories remain searchable while
        // returned memory stays bounded by `limit`.
        let needle: Vec<char> = trimmed.chars().flat_map(char::to_lowercase).collect();
        let mut meta = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS}
             FROM sessions s
             JOIN hosts h ON h.host_id = s.host_id
             WHERE (?1 IS NULL OR s.host_id IN (SELECT value FROM json_each(?1)))
             ORDER BY COALESCE(s.updated_at, s.started_at, 0) DESC, s.session_id"
        ))?;
        let mut meta_rows = meta.query(params![hosts_json.as_deref()])?;
        while let Some(row) = meta_rows.next()? {
            // Column indices in `COLUMNS`:
            // 2 = h.label, 3 = s.agent, 6 = s.title, 7 = s.model, 8 = s.cwd, 9 = s.branch
            if !needle.is_empty() && !row_matches_metadata(row, &needle, history)? {
                continue;
            }
            if let Some(session) = session(row)?
                && include(&session)
                && seen.insert(session.id.clone())
            {
                results.push(SessionMatch {
                    session,
                    snippet: None,
                });
                if results.len() >= limit {
                    return Ok(results);
                }
            }
        }

        // Phase 2: full-text search over event tools and bodies (`events_fts`).
        let Some(fts) = fts_query(trimmed) else {
            return Ok(results);
        };
        // Stream past excluded projects until enough eligible sessions
        // match. The ordinary sidebar query has no additional predicate.
        let fts = if history {
            format!("text : ({fts})")
        } else {
            fts
        };
        let fetch = if history { -1 } else { limit as i64 };
        // Keep message bodies out of SQLite's grouping and sort buffers.
        // Read a single excerpt only after accepting a session. FTS5 places
        // it around the matching words even at the end of a long reply.
        let mut excerpt = self.connection.prepare_cached(if history {
            "SELECT NULL, snippet(events_fts, 1, '', '', '…', 18)
             FROM events_fts WHERE rowid = ?1 AND events_fts MATCH ?2"
        } else {
            "SELECT tool, text FROM events WHERE id = ?1"
        })?;
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS}, MAX(e.id)
             FROM events_fts
             JOIN events e ON e.id = events_fts.rowid
             JOIN sessions s ON s.session_id = e.session_id
             JOIN hosts h ON h.host_id = s.host_id
             WHERE events_fts MATCH ?1
               AND (NOT ?4 OR e.kind IN ('user', 'agent'))
               AND (?2 IS NULL OR s.host_id IN (SELECT value FROM json_each(?2)))
             GROUP BY s.session_id
             ORDER BY COALESCE(s.updated_at, s.started_at, 0) DESC, s.session_id
             LIMIT ?3"
        ))?;
        let fts_rows = statement.query_map(
            params![&fts, hosts_json.as_deref(), fetch, history],
            |row| Ok((session(row)?, row.get::<_, i64>(20)?)),
        )?;
        for row in fts_rows {
            let (Some(session), id) = row? else {
                continue;
            };
            if include(&session) && seen.insert(session.id.clone()) {
                let body = |row: &rusqlite::Row<'_>| {
                    let tool: Option<String> = row.get(0)?;
                    let text: String = row.get(1)?;
                    Ok(format_snippet(tool.as_deref(), &text, trimmed))
                };
                let snippet = if history {
                    excerpt.query_row(params![id, &fts], body)?
                } else {
                    excerpt.query_row([id], body)?
                };
                results.push(SessionMatch { session, snippet });
                if results.len() >= limit {
                    break;
                }
            }
        }
        Ok(results)
    }
}

/// Checks the borrowed metadata columns of a `COLUMNS` row without allocating
/// `Session` strings for non-matching rows.
fn row_matches_metadata(
    row: &rusqlite::Row<'_>,
    needle: &[char],
    history: bool,
) -> rusqlite::Result<bool> {
    if history
        && row.get_ref(3)? == ValueRef::Text(b"agy")
        && contains_ignore_case("Antigravity", needle)
    {
        return Ok(true);
    }
    // 6 = title, 9 = branch, 8 = cwd, 7 = model, 2 = host label, 3 = agent
    // History is local to one host. Match the native session ID instead of its host label.
    for index in [6usize, 9, 8, 7, if history { 4 } else { 2 }, 3] {
        if let ValueRef::Text(bytes) = row.get_ref(index)?
            && let Ok(text) = std::str::from_utf8(bytes)
            && contains_ignore_case(text, needle)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Unicode case-insensitive substring match using the same `char::to_lowercase`
/// expansion rules as `sheprd-gpui`'s sidebar search `find`.
fn contains_ignore_case(text: &str, needle: &[char]) -> bool {
    if needle.is_empty() {
        return false;
    }
    text.char_indices()
        .any(|(start, _)| starts_with_ignore_case(&text[start..], needle))
}

fn starts_with_ignore_case(text: &str, mut pending: &[char]) -> bool {
    for ch in text.chars() {
        for lower in ch.to_lowercase() {
            let Some((first, rest)) = pending.split_first() else {
                break;
            };
            if *first != lower {
                return false;
            }
            pending = rest;
        }
        if pending.is_empty() {
            return true;
        }
    }
    false
}

/// Converts arbitrary user text into a safe FTS5 `MATCH` expression.
/// Each whitespace-separated token with at least one alphanumeric character is
/// quoted as a phrase with prefix matching so FTS5 operators and punctuation
/// never raise a syntax error.
pub(super) fn fts_query(query: &str) -> Option<String> {
    let mut parts = Vec::new();
    for raw in query.split_whitespace() {
        if !raw.chars().any(char::is_alphanumeric) {
            continue;
        }
        let mut quoted = String::with_capacity(raw.len() + 3);
        quoted.push('"');
        for ch in raw.chars() {
            if ch == '"' {
                quoted.push('"');
            }
            quoted.push(ch);
        }
        quoted.push_str("\"*");
        parts.push(quoted);
        if parts.len() >= MAX_FTS_TOKENS {
            break;
        }
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Builds a readable single-line snippet from a matched event. Prefixes the
/// tool name when the tool matched or the body is empty.
fn format_snippet(tool: Option<&str>, text: &str, query: &str) -> Option<String> {
    let body = collapse_whitespace(text);
    let tool = tool.map(str::trim).filter(|name| !name.is_empty());
    match (tool, body.is_empty()) {
        (Some(tool), true) => Some(tool.to_owned()),
        (Some(tool), false) if !contains_any_token(&body, query) => Some(format!("{tool}: {body}")),
        (_, false) => Some(body),
        (None, true) => None,
    }
}

fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(256));
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                space = true;
            }
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(ch);
        }
    }
    out
}

fn contains_any_token(haystack: &str, query: &str) -> bool {
    let lower = haystack.to_lowercase();
    query
        .split_whitespace()
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .any(|token| lower.contains(&token.to_lowercase()))
}
