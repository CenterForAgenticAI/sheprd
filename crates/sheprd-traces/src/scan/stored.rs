//! Agents that keep their sessions in a SQLite database of their own rather
//! than one file each: Antigravity and OpenCode. The database is opened read
//! only and only listed on each scan; a session is read again, up to its
//! newest [`MAX_SESSION`], when its last change moved. It is never watched: these agents write to it
//! constantly, so the regular rescan picks changes up.
use super::{Batch, MAX_RECORD, PreparedUpdate, Root, open, session_id};
use crate::{
    Host,
    parse::{MAX_FIELD, Parser, bounded},
    redact::Redactor,
    store::Cursor,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sheprd_client::herdr::AgentKind;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

/// How long an indexed session must have been quiet to be read again. Each
/// reading replaces all of it, here and on every connected computer.
const QUIET: i64 = 60_000;
/// The most sessions listed, the newest ones.
const MAX_SESSIONS: i64 = 5_000;
/// How much of a session is read, its newest part: every change reads it
/// again, and an agent may write anything of any size into it.
const MAX_SESSION: u64 = 64 * 1024 * 1024;
/// What reading a part costs beside its text, so empty ones count as well.
const PART: u64 = 64;
/// How many events of a session are held before they are handed on: a long
/// session is indexed in pieces, and never kept in memory whole.
const PIECE: usize = 1024;
/// Names this way of reading; a new one reads every session again.
const IDENT: &str = "stored:2";
/// Antigravity's completed cursor also tracks the separate transcript file.
const AGY_IDENT: &str = "stored:2:agy:";
/// Kept while a session's later pieces are still to come. A scan that stops
/// between two leaves it, and the next one reads the session again. Which
/// reading and which of its pieces follow: another process may be reading the
/// same session, and neither may go on from what the other kept.
const PARTIAL: &str = "stored:2:partial";

/// Whether `agent` keeps its sessions in a database.
pub(crate) fn stored(agent: AgentKind) -> bool {
    matches!(agent, AgentKind::Antigravity | AgentKind::Opencode)
}

#[derive(Debug, Eq, PartialEq)]
struct Listed {
    id: String,
    title: String,
    cwd: Option<String>,
    started: Option<i64>,
    updated: i64,
}

fn database(root: &Root) -> PathBuf {
    root.dir.join(match root.agent {
        AgentKind::Antigravity => "conversation_summaries.db",
        _ => "opencode.db",
    })
}

/// Opens `path` to read, or nothing when it is not a plain file.
fn connect(path: &Path) -> rusqlite::Result<Option<Connection>> {
    if !fs::symlink_metadata(path).is_ok_and(|found| found.is_file()) {
        return Ok(None);
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_millis(250))?;
    connection.pragma_update(None, "query_only", true)?;
    connection.pragma_update(None, "trusted_schema", false)?;
    Ok(Some(connection))
}

/// The top-level sessions, newest first. Subagents belong to their parent's
/// tool calls, and a session nothing was said in is not one yet.
fn list(connection: &Connection, agent: AgentKind) -> rusqlite::Result<Vec<Listed>> {
    if agent == AgentKind::Antigravity {
        let mut statement = connection.prepare(
            "SELECT conversation_id, substr(coalesce(title, ''), 1, 512),
                    substr(coalesce(workspace_uris, '[]'), 1, 16384), last_modified_time
             FROM conversation_summaries
             WHERE coalesce(parent_conversation_id, '') = '' AND step_count > 0
             ORDER BY last_modified_time DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([MAX_SESSIONS], |row| {
            // As text whatever the column's declared type says.
            let time: String = row.get(3)?;
            Ok(Listed {
                id: row.get(0)?,
                title: row.get(1)?,
                cwd: folder(&row.get::<_, String>(2)?),
                started: None,
                updated: chrono::DateTime::parse_from_rfc3339(&time.replacen(' ', "T", 1))
                    .map(|time| time.timestamp_millis())
                    .unwrap_or_default(),
            })
        })?;
        return rows.collect();
    }
    let mut statement = connection.prepare(
        "SELECT id, title, directory, time_created, time_updated FROM session
         WHERE parent_id IS NULL ORDER BY time_updated DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([MAX_SESSIONS], |row| {
        Ok(Listed {
            id: row.get(0)?,
            title: row.get(1)?,
            cwd: row.get(2)?,
            started: row.get(3)?,
            updated: row.get(4)?,
        })
    })?;
    rows.collect()
}

/// The first folder of Antigravity's `["file:///home/me/app"]`.
fn folder(uris: &str) -> Option<String> {
    let uris: Vec<String> = serde_json::from_str(uris).ok()?;
    let path = uris.iter().find_map(|uri| uri.strip_prefix("file://"))?;
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((byte, after)) = rest.split_first() {
        let escaped = (*byte == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(escaped.unwrap_or(*byte));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }
    let path = String::from_utf8(bytes).ok()?;
    // `file:///C:/code` names `C:/code`.
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => path[1..].to_owned(),
        _ => path,
    };
    (!path.is_empty()).then_some(path)
}

/// Whether `id` is safe as one folder name; it comes from the database.
fn plain(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_FIELD
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Why a session was not read to its end.
enum Halt {
    /// The scan was told to stop.
    Stopped,
    /// What was read could not be kept, which ends the scan.
    Index(crate::Error),
    /// Its transcript is not written yet, or is gone: what is indexed stays,
    /// and the next scan looks again.
    Missing,
    /// This session cannot be read; the others may.
    Unreadable(String),
}

impl From<rusqlite::Error> for Halt {
    fn from(error: rusqlite::Error) -> Self {
        Self::Unreadable(error.to_string())
    }
}

impl From<std::io::Error> for Halt {
    fn from(error: std::io::Error) -> Self {
        Self::Unreadable(error.to_string())
    }
}

/// One session as it is read, handed to the batch a piece at a time.
struct Reading<'a, S> {
    agent: AgentKind,
    batch: &'a mut Batch,
    cursor: Cursor,
    events: Vec<crate::Event>,
    path: &'a str,
    /// The pieces handed on so far.
    pieces: usize,
    previous: Option<(String, u64)>,
    /// Tells this reading from any other.
    reading: Uuid,
    redactor: &'a Redactor,
    restart: bool,
    session: &'a Listed,
    step: &'a mut S,
}

impl<S: FnMut(&mut Batch) -> crate::Result<bool>> Reading<'_, S> {
    /// The tokens these agents report count in the session's own totals.
    /// They stay out of Usage, whose prices do not cover these plans.
    fn record(&mut self, at: u64, record: &Value) -> Result<(), Halt> {
        self.cursor.parser.value(
            self.agent,
            at,
            record,
            self.redactor,
            &mut self.events,
            &mut Vec::new(),
        );
        if self.events.len() < PIECE {
            return Ok(());
        }
        self.pieces += 1;
        self.hand_on(format!("{PARTIAL}:{}:{}", self.reading, self.pieces));
        match (self.step)(self.batch) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Halt::Stopped),
            Err(error) => Err(Halt::Index(error)),
        }
    }

    /// Gives the batch the events read since the last piece. Only the first
    /// piece replaces what was indexed of the session before.
    fn hand_on(&mut self, ident: String) {
        let meta = &mut self.cursor.parser.meta;
        meta.native_id = Some(self.session.id.clone());
        // A database holds any text; replication refuses more than a field.
        meta.cwd = (self.session.cwd.as_deref()).map(|cwd| bounded(cwd, MAX_FIELD));
        meta.started_at = self.session.started.or(meta.started_at);
        meta.updated_at = Some(self.session.updated);
        self.cursor.ident.clone_from(&ident);
        let next = Some((ident, self.cursor.offset));
        self.batch.push(PreparedUpdate {
            agent: self.agent,
            path: self.path.to_owned(),
            previous: std::mem::replace(&mut self.previous, next),
            cursor: self.cursor.clone(),
            events: std::mem::take(&mut self.events),
            usage: Vec::new(),
            restart: std::mem::take(&mut self.restart),
        });
    }
}

/// Moves `file`, `length` long, to the first whole line of its last `most`
/// bytes, and says where that is.
fn newest(file: &mut (impl Read + Seek), length: u64, most: u64) -> std::io::Result<u64> {
    let Some(before) = length.checked_sub(most + 1) else {
        return Ok(0);
    };
    // From the byte before, so a line that starts right there is kept.
    file.seek(SeekFrom::Start(before))?;
    let skipped = BufReader::new(file.by_ref().take(most + 1)).skip_until(b'\n')?;
    file.seek(SeekFrom::Start(before + skipped as u64))
}

fn antigravity<S: FnMut(&mut Batch) -> crate::Result<bool>>(
    root: &Root,
    into: &mut Reading<'_, S>,
    saved: Option<Cursor>,
) -> Result<(), Halt> {
    let path = root
        .dir
        .join("brain")
        .join(&into.session.id)
        .join(".system_generated/logs/transcript.jsonl");
    let Some(mut file) = open::beneath(&root.dir, &path)? else {
        return Err(Halt::Missing);
    };
    // Only what is there now: the agent may be writing as fast as this reads.
    let metadata = file.metadata()?;
    let length = metadata.len();
    if length == 0 {
        return Err(Halt::Missing);
    }
    // A transcript can grow without the catalog timestamp advancing, and
    // a catalog rename or move need not touch the transcript at all.
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default()
        .as_nanos();
    let ident = format!("{AGY_IDENT}{length}:{modified}");
    if let Some(saved) = saved.filter(|cursor| cursor.ident == ident) {
        let title = into.cursor.parser.meta.title.take();
        into.cursor.parser = saved.parser;
        let meta = &mut into.cursor.parser.meta;
        let cwd = into
            .session
            .cwd
            .as_deref()
            .map(|cwd| bounded(cwd, MAX_FIELD));
        if saved.offset == into.cursor.offset
            && meta.cwd == cwd
            && title
                .as_ref()
                .is_none_or(|t| Some(t) == meta.title.as_ref())
        {
            return Ok(());
        }
        if title.is_some() {
            meta.title = title;
        }
        into.restart = false;
        into.hand_on(ident);
        return Ok(());
    }
    let mut offset = newest(&mut file, length, MAX_SESSION)?;
    let mut transcript = BufReader::new(file.take(length - offset));
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut transcript)
            .take(MAX_RECORD as u64)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            into.hand_on(ident);
            return Ok(());
        }
        let skipped = if read == MAX_RECORD && !line.ends_with(b"\n") {
            transcript.skip_until(b'\n')?
        } else {
            0
        };
        if skipped == 0
            && let Ok(record) = serde_json::from_slice(&line)
        {
            into.record(offset, &record)?;
        }
        offset += (read + skipped) as u64;
    }
}

/// The parts of a message that can be read, in the order they were said.
const PARTS: &str = "FROM message m JOIN part p ON p.message_id = m.id
     WHERE m.session_id = ?1 AND length(p.data) <= ?2 AND length(m.data) <= ?2";

/// The oldest part among the last `most` bytes of `session`, by its message's
/// time, its message, and its own ID. Only sizes are read, not the parts.
fn oldest_kept(
    connection: &Connection,
    session: &str,
    most: u64,
) -> rusqlite::Result<Option<(i64, String, String)>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT m.time_created, m.id, p.id, octet_length(p.data) + octet_length(m.data) {PARTS}
         ORDER BY m.time_created DESC, m.id DESC, p.id DESC"
    ))?;
    let mut rows = statement.query(rusqlite::params![session, MAX_RECORD as i64])?;
    let (mut kept, mut size) = (None, 0_u64);
    while let Some(row) = rows.next()? {
        let text = u64::try_from(row.get::<_, i64>(3)?).unwrap_or_default();
        size = size.saturating_add(text + PART);
        if size > most {
            break;
        }
        kept = Some((row.get(0)?, row.get(1)?, row.get(2)?));
    }
    Ok(kept)
}

fn opencode<S: FnMut(&mut Batch) -> crate::Result<bool>>(
    connection: &Connection,
    into: &mut Reading<'_, S>,
) -> Result<(), Halt> {
    let Some((time, message, part)) = oldest_kept(connection, &into.session.id, MAX_SESSION)?
    else {
        return Ok(());
    };
    let mut statement = connection.prepare_cached(&format!(
        "SELECT m.id, m.time_created, m.data, p.data {PARTS}
         AND (m.time_created, m.id, p.id) >= (?3, ?4, ?5)
         ORDER BY m.time_created, m.id, p.id"
    ))?;
    let id = &into.session.id;
    let mut rows = statement.query(rusqlite::params![
        id,
        MAX_RECORD as i64,
        time,
        message,
        part
    ])?;
    let (mut last, mut at) = (String::new(), 0);
    while let Some(row) = rows.next()? {
        let message_id: String = row.get(0)?;
        let time: i64 = row.get(1)?;
        let parsed = |index| -> rusqlite::Result<Value> {
            Ok(serde_json::from_str(&row.get::<_, String>(index)?).unwrap_or_default())
        };
        let (mut message, part) = (parsed(2)?, parsed(3)?);
        let first = message_id != last;
        last = message_id;
        let record = json!({
            "timestamp": chrono::DateTime::from_timestamp_millis(time).map(|time| time.to_rfc3339()),
            "role": message["role"].take(),
            "model": message["modelID"].take(),
            "tokens": if first { message["tokens"].take() } else { Value::Null },
            "part": part,
        });
        into.record(at, &record)?;
        at += 1;
    }
    Ok(())
}

/// Adds what `root`'s sessions gained to `batch`, committing through
/// `commit` when it fills up. A database that cannot be read is reported
/// and left for the next scan.
pub(super) fn scan(
    root: &Root,
    host: &Host,
    redactor: &Redactor,
    now: i64,
    batch: &mut Batch,
    mut step: impl FnMut(&mut Batch) -> crate::Result<bool>,
    cursor: impl Fn(&str) -> crate::Result<Option<Cursor>>,
) -> crate::Result<()> {
    let path = database(root);
    let read = connect(&path).and_then(|found| {
        found
            .map(|connection| list(&connection, root.agent).map(|listed| (connection, listed)))
            .transpose()
    });
    let (connection, listed) = match read {
        Ok(Some(found)) => found,
        Ok(None) => return Ok(()),
        Err(error) => {
            let skipped = format!("{}: {error}", path.display());
            batch.report.skipped.push(skipped);
            return Ok(());
        }
    };
    for session in listed.into_iter().filter(|session| plain(&session.id)) {
        if !step(batch)? {
            return Ok(());
        }
        batch.report.files += 1;
        let key = format!("{}#{}", path.display(), session.id);
        let updated = u64::try_from(session.updated).unwrap_or_default();
        let saved = cursor(&key)?.filter(|c| c.counted);
        let previous = saved.as_ref().map(|c| (c.ident.clone(), c.offset));
        if let Some((ident, offset)) = &previous {
            let quiet = now.saturating_sub(session.updated) >= QUIET;
            match root.agent {
                AgentKind::Antigravity if ident.starts_with(AGY_IDENT) && !quiet => continue,
                AgentKind::Opencode if ident == IDENT && (*offset == updated || !quiet) => continue,
                _ => {}
            }
        }
        let mut parser = Parser::new();
        parser.name(&session.title, redactor);
        let mut read = Reading {
            agent: root.agent,
            batch: &mut *batch,
            cursor: Cursor {
                session_id: session_id(&host.id, root.agent, Path::new(&session.id)),
                ident: String::new(),
                offset: updated,
                parser,
                counted: true,
            },
            events: Vec::new(),
            path: &key,
            pieces: 0,
            reading: Uuid::new_v4(),
            restart: previous.is_some(),
            previous,
            redactor,
            session: &session,
            step: &mut step,
        };
        let ended = match root.agent {
            AgentKind::Antigravity => antigravity(root, &mut read, saved),
            _ => opencode(&connection, &mut read).map(|()| read.hand_on(IDENT.to_owned())),
        };
        match ended {
            Ok(()) => {}
            Err(Halt::Stopped) => return Ok(()),
            Err(Halt::Index(error)) => return Err(error),
            Err(Halt::Missing) => {}
            Err(Halt::Unreadable(error)) => batch.report.skipped.push(format!("{key}: {error}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_session_left_half_read_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = Root {
            agent: AgentKind::Opencode,
            dir: dir.path().to_owned(),
        };
        Connection::open(database(&root))
            .unwrap()
            .execute_batch(
                r#"CREATE TABLE session (id TEXT, parent_id TEXT, directory TEXT, title TEXT,
                    time_created INTEGER, time_updated INTEGER);
                 CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
                 CREATE TABLE part (id TEXT, message_id TEXT, data TEXT);
                 INSERT INTO session VALUES ('s', NULL, '/a', 'Long', 1, 2);
                 INSERT INTO message VALUES ('m', 's', 1, '{"role":"user"}');
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
                 INSERT INTO part SELECT printf('%05d', i), 'm', '{"type":"text","text":"x"}' FROM n;"#,
            )
            .unwrap();
        let host = Host {
            id: "h".into(),
            label: "h".into(),
            os: "linux".into(),
            user: "u".into(),
        };
        // Scans until `pieces` were handed on, from where `head` says.
        let read = |pieces: usize, head: Option<Cursor>| {
            let mut batch = Batch::default();
            scan(
                &root,
                &host,
                &Redactor::new(None),
                i64::MAX,
                &mut batch,
                |batch| Ok(batch.updates.len() < pieces),
                |_| Ok(head.clone()),
            )
            .unwrap();
            batch.updates
        };
        let left = read(1, None).pop().unwrap().cursor;
        assert!(left.ident.starts_with(PARTIAL) && left.offset == 2);
        let whole = read(usize::MAX, Some(left));
        // Each piece goes only after the one before it, of the same reading:
        // the index refuses the rest of a reading another one replaced.
        let other = read(usize::MAX, None);
        let mut kept: Vec<_> = (whole.iter().chain(&other))
            .map(|piece| piece.cursor.ident.as_str())
            .filter(|ident| *ident != IDENT)
            .collect();
        kept.sort_unstable();
        kept.dedup();
        assert_eq!(kept.len(), 4);
        for pieces in [&whole, &other] {
            for pair in pieces.windows(2) {
                let after = pair[1].previous.as_ref().unwrap();
                assert_eq!(after.0, pair[0].cursor.ident);
            }
        }
        let restarts: Vec<_> = whole.iter().map(|piece| piece.restart).collect();
        assert_eq!(restarts, [true, false, false]);
        assert_eq!(
            whole.iter().map(|piece| piece.events.len()).sum::<usize>(),
            3000
        );
        let done = &whole[2].cursor;
        assert_eq!(done.ident, IDENT);
        assert!(read(usize::MAX, Some(done.clone())).is_empty());
    }

    #[test]
    fn the_newest_whole_lines_of_a_long_transcript_are_read() {
        let text = "one\ntwo\nthree\n";
        for (most, rest) in [
            (100, text),
            (14, text),
            (10, "two\nthree\n"),
            (9, "three\n"),
            (6, "three\n"),
            (3, ""),
        ] {
            let mut file = std::io::Cursor::new(text);
            let start = newest(&mut file, text.len() as u64, most).unwrap();
            let mut read = String::new();
            file.read_to_string(&mut read).unwrap();
            assert_eq!(read, rest, "{most}");
            assert_eq!(start as usize, text.len() - rest.len());
        }
    }

    #[test]
    fn the_newest_parts_of_a_long_session_are_read() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
                 CREATE TABLE part (id TEXT, message_id TEXT, data TEXT);
                 INSERT INTO message VALUES ('b', 's', 1, '{}'), ('a', 's', 2, '{}'),
                    ('c', 'other', 3, '{}');
                 INSERT INTO part VALUES ('1', 'b', '12345678'), ('2', 'b', '12345678'),
                    ('3', 'a', '12345678'), ('4', 'c', '12345678');",
            )
            .unwrap();
        let oldest = |most| {
            oldest_kept(&connection, "s", most)
                .unwrap()
                .map(|(_, _, part)| part)
        };
        assert_eq!(oldest(3 * (10 + PART)).as_deref(), Some("1"));
        assert_eq!(oldest(3 * (10 + PART) - 1).as_deref(), Some("2"));
        assert_eq!(oldest(10 + PART).as_deref(), Some("3"));
        assert_eq!(oldest(9 + PART), None);
    }

    #[test]
    fn the_first_file_folder_is_decoded() {
        for (uris, expected) in [
            (r#"["file:///home/me/my%20app"]"#, Some("/home/me/my app")),
            (r#"["vscode://x","file:///srv/a"]"#, Some("/srv/a")),
            (r#"["file:///C:/code/app"]"#, Some("C:/code/app")),
            (r#"["file:///a%zz"]"#, Some("/a%zz")),
            // Not a drive: cutting its first byte would split a character.
            (r#"["file://é:x"]"#, Some("é:x")),
            (r#"["file://ab:x"]"#, Some("ab:x")),
            ("[]", None),
            ("", None),
        ] {
            assert_eq!(folder(uris).as_deref(), expected, "{uris}");
        }
    }
}
