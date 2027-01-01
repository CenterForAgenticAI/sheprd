//! Finds the agents' session files on this host and indexes what each
//! gained since the last scan. Only complete lines are read; a partial last
//! line waits for the next scan. A replaced or shrunken file is read again
//! from the start.
use crate::{
    Error, Host, Result, Store, StoreWriterHandle,
    parse::Parser,
    redact::Redactor,
    store::{Cursor, Update, cursor_head},
    usage::Usage,
};
use serde::Serialize;
use sheprd_client::herdr::AgentKind;
use std::{
    fs::{self, Metadata},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

mod antigravity;
mod backfill;
mod chats;
mod open;

/// The most bytes read from one file in one scan; the rest waits.
const CHUNK: u64 = 32 * 1024 * 1024;
/// Longer records (pasted images, huge tool output) are skipped whole.
const MAX_RECORD: usize = 4 * 1024 * 1024;
/// How deep below a root session files are looked for.
const DEPTH: usize = 4;
/// The most session files one root yields.
const MAX_FILES: usize = 20_000;

/// A directory where one agent keeps its session files.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub agent: AgentKind,
    pub dir: PathBuf,
}

/// What a scan did.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Report {
    pub files: usize,
    pub changed: usize,
    pub events: usize,
    /// Files that could not be read, with why.
    pub skipped: Vec<String>,
    /// The sessions that changed, each once, in the order first changed.
    pub sessions: Vec<String>,
}

/// Indexes every session file under `roots` into `store` as `host`'s, at
/// `now` (Unix milliseconds).
pub fn index(
    store: &mut Store,
    host: &Host,
    roots: &[Root],
    redactor: &Redactor,
    now: i64,
) -> Result<Report> {
    Backend::Direct(store).index(host, roots, redactor, now)
}

/// Indexes every session file under `roots` using `reader` for unchanged-file
/// cursor checks and `writer` (`write_low`) for bounded commits, keeping file
/// I/O, JSON parsing, and redaction off the writer thread.
pub fn index_with_writer(
    reader: &Store,
    writer: &StoreWriterHandle,
    host: &Host,
    roots: &[Root],
    redactor: &Redactor,
    now: i64,
) -> Result<Report> {
    Backend::Writer {
        reader,
        writer,
        stop: None,
        cancelled: None,
    }
    .index(host, roots, redactor, now)
}

/// Indexes only `paths`, which a watcher reported changed. Paths outside
/// `roots`, too deep, or not session files are ignored; a path that no
/// longer exists is left as last indexed.
pub fn index_paths(
    store: &mut Store,
    host: &Host,
    roots: &[Root],
    paths: &[PathBuf],
    redactor: &Redactor,
) -> Result<Report> {
    Backend::Direct(store).index_paths(host, roots, paths, redactor)
}

/// Indexes only `paths`, keeping file reading, parsing, and redaction on the
/// caller thread (`reader`) and committing bounded batches via `writer`'s
/// low-priority lane.
pub fn index_paths_with_writer(
    reader: &Store,
    writer: &StoreWriterHandle,
    host: &Host,
    roots: &[Root],
    paths: &[PathBuf],
    redactor: &Redactor,
) -> Result<Report> {
    Backend::Writer {
        reader,
        writer,
        stop: None,
        cancelled: None,
    }
    .index_paths(host, roots, paths, redactor)
}

/// Whether `path` has a permitted session-file spelling beneath `root`.
/// File types and links are checked while opening its components.
pub(crate) fn session_file(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let parts = relative.components().count();
    parts > 0
        && parts <= DEPTH + 1
        && path.extension().is_some_and(|ext| ext == "jsonl")
        && relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(name) if name != "subagents"))
}

/// Use the exact spelling a directory walk would store in SQLite. Reported
/// paths can use mixed Windows separators or redundant components. Preserve
/// the configured root and never resolve symlinks inside it.
pub(crate) fn reported_file<'a>(roots: &'a [Root], path: &Path) -> Option<(&'a Root, PathBuf)> {
    let root = roots
        .iter()
        .find(|root| root.agent != AgentKind::Antigravity && session_file(&root.dir, path))?;
    let relative = path.strip_prefix(&root.dir).ok()?;
    let mut file = root.dir.clone();
    file.extend(relative.components());
    Some((root, file))
}

struct PreparedUpdate {
    agent: AgentKind,
    path: String,
    previous: Option<(String, u64)>,
    cursor: Cursor,
    events: Vec<crate::Event>,
    usage: Vec<Usage>,
    restart: bool,
}

/// Reads and parses what `path` gained without mutating SQLite, returning
/// `None` when the file is unchanged.
fn prepare_file(
    reader: &Store,
    host: &Host,
    root: &Root,
    path: &Path,
    redactor: &Redactor,
    pending: Option<&Cursor>,
) -> Result<Option<PreparedUpdate>> {
    let io = |source| Error::Io {
        path: path.to_owned(),
        source,
    };
    // While a batch is open, use the parser and offset from its last
    // complete line. The persisted cursor still guards the eventual commit.
    let key = path.to_string_lossy();
    let head = match pending {
        Some(cursor) => Some((cursor.ident.clone(), cursor.offset)),
        None => cursor_head(&reader.connection, &host.id, &key)?,
    };
    let unchanged = |id: &str, len: u64| {
        head.as_ref()
            .is_some_and(|(head, offset)| *offset == len && head == id)
    };
    if stat_unchanged(path, unchanged) {
        return Ok(None);
    }
    let Some(mut handle) = open::file(&root.dir, path).map_err(io)? else {
        return Ok(None);
    };
    let agent = root.agent;
    let metadata = handle.metadata().map_err(io)?;
    let ident = ident(&handle, &metadata);
    if unchanged(&ident, metadata.len()) {
        return Ok(None);
    }
    let saved = match pending {
        Some(cursor) => Some(cursor.clone()),
        None => reader.cursor(&host.id, &key)?,
    };
    let previous = saved
        .as_ref()
        .filter(|cursor| cursor.counted)
        .map(|cursor| (cursor.ident.clone(), cursor.offset));
    let restart = saved
        .as_ref()
        .is_some_and(|cursor| cursor.ident != ident || cursor.offset > metadata.len());
    let mut cursor = match saved {
        Some(cursor) if !restart => cursor,
        _ => Cursor {
            session_id: session_id(&host.id, agent, path),
            ident,
            offset: 0,
            parser: Parser::new(),
            counted: true,
        },
    };
    // A file indexed before usage was recorded counts what it already held.
    let mut usage = Vec::new();
    let counting = !cursor.counted;
    if counting {
        let (parser, found) =
            backfill::read(&mut handle, cursor.offset, agent, redactor).map_err(io)?;
        cursor.parser = parser;
        cursor.counted = true;
        usage = found;
    }
    if cursor.offset == metadata.len() && !restart && !counting {
        return Ok(None);
    }
    handle.seek(SeekFrom::Start(cursor.offset)).map_err(io)?;
    let mut bytes = Vec::new();
    handle
        .take(CHUNK.min(metadata.len() - cursor.offset))
        .read_to_end(&mut bytes)
        .map_err(io)?;
    // Only complete lines; a record still being written waits.
    let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        if bytes.len() as u64 >= CHUNK {
            // One record larger than a whole chunk: skip past it.
            cursor.offset += bytes.len() as u64;
        } else if !restart && !counting {
            return Ok(None);
        }
        return Ok(Some(PreparedUpdate {
            previous,
            agent,
            path: key.into_owned(),
            cursor,
            events: Vec::new(),
            usage,
            restart,
        }));
    };
    let mut events = Vec::new();
    let mut offset = cursor.offset;
    for line in bytes[..=end].split(|byte| *byte == b'\n') {
        let start = offset;
        offset += line.len() as u64 + 1;
        if line.is_empty() || line.len() > MAX_RECORD {
            continue;
        }
        if let Ok(line) = std::str::from_utf8(line) {
            cursor
                .parser
                .read(agent, start, line, redactor, &mut events, &mut usage);
        }
    }
    // The split yields one empty piece after the final newline.
    cursor.offset = offset - 1;
    Ok(Some(PreparedUpdate {
        previous,
        agent,
        path: key.into_owned(),
        cursor,
        events,
        usage,
        restart,
    }))
}

/// Only parsed, redacted updates are retained across watcher notifications.
/// Keep the same memory and transaction limits for catch-up and live appends.
#[derive(Default)]
pub(crate) struct Batch {
    report: Report,
    updates: Vec<PreparedUpdate>,
    rows: usize,
}

impl Batch {
    pub(crate) fn prepare(
        &mut self,
        reader: &Store,
        host: &Host,
        root: &Root,
        path: &Path,
        redactor: &Redactor,
    ) -> Result<()> {
        self.prepare_with_summary(reader, host, root, path, redactor, None)
    }

    fn prepare_with_summary(
        &mut self,
        reader: &Store,
        host: &Host,
        root: &Root,
        path: &Path,
        redactor: &Redactor,
        summary: Option<antigravity::Summary>,
    ) -> Result<()> {
        self.report.files += 1;
        let key = path.to_string_lossy();
        let pending = self.updates.iter_mut().find(|u| u.path == key);
        let cursor = pending.as_deref().map(|u| &u.cursor);
        let mut next = match prepare_file(reader, host, root, path, redactor, cursor) {
            Ok(Some(mut update)) => {
                if let Some(summary) = summary {
                    summary.apply(host, &mut update, redactor);
                }
                update
            }
            Ok(None) => {
                // A catalog edit can arrive without a new transcript line.
                // Only refresh sessions we already indexed, keeping the
                // parser, usage and optimistic cursor guard intact.
                let Some(summary) = summary else {
                    return Ok(());
                };
                let saved = match cursor {
                    Some(cursor) => Some(cursor.clone()),
                    None => reader.cursor(&host.id, &key)?,
                };
                let Some(update) = summary.refresh(host, &key, saved, redactor) else {
                    return Ok(());
                };
                update
            }
            Err(Error::Io { path, source }) => {
                self.report
                    .skipped
                    .push(format!("{}: {source}", path.display()));
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        self.rows += next.events.len() + next.usage.len();
        if let Some(old) = pending {
            if next.restart {
                // A rotation invalidates even the uncommitted part of this file.
                self.rows -= old.events.len() + old.usage.len();
                next.previous = old.previous.take();
                *old = next;
            } else {
                old.cursor = next.cursor;
                old.events.append(&mut next.events);
                old.usage.append(&mut next.usage);
            }
        } else {
            self.report.changed += 1;
            if !self.report.sessions.contains(&next.cursor.session_id) {
                self.report.sessions.push(next.cursor.session_id.clone());
            }
            self.updates.push(next);
        }
        Ok(())
    }

    pub(crate) fn full(&self) -> bool {
        self.updates.len() >= 32 || self.rows >= 256
    }

    pub(crate) fn commit(&mut self, backend: &mut Backend<'_>, host: &Host) -> Result<()> {
        if !self.updates.is_empty() {
            self.report.events += backend.flush(host, std::mem::take(&mut self.updates))?;
            self.rows = 0;
        }
        Ok(())
    }

    pub(crate) fn finish(mut self, backend: &mut Backend<'_>, host: &Host) -> Result<Report> {
        self.commit(backend, host)?;
        Ok(self.report)
    }
}

pub(crate) enum Backend<'a> {
    Direct(&'a mut Store),
    Writer {
        reader: &'a Store,
        writer: &'a StoreWriterHandle,
        stop: Option<&'a AtomicBool>,
        cancelled: Option<&'a Arc<AtomicBool>>,
    },
}

impl Backend<'_> {
    fn stopped(&self) -> bool {
        matches!(self, Self::Writer { stop: Some(stop), .. } if stop.load(Ordering::Acquire))
    }

    pub(crate) fn store(&self) -> &Store {
        match self {
            Self::Direct(store) => store,
            Self::Writer { reader, .. } => reader,
        }
    }

    pub(crate) fn index(
        &mut self,
        host: &Host,
        roots: &[Root],
        redactor: &Redactor,
        now: i64,
    ) -> Result<Report> {
        match self {
            Self::Direct(store) => store.host(host, "local", now)?,
            Self::Writer { writer, .. } => {
                let host = host.clone();
                writer.write_low(move |store| store.host(&host, "local", now))?;
            }
        }
        let files = roots.iter().flat_map(|root| {
            let files = if root.agent == AgentKind::Antigravity {
                antigravity::files(root)
            } else {
                let mut files = Vec::new();
                walk(&root.dir, DEPTH, &mut files);
                files.sort();
                files.into_iter().map(|path| (path, None)).collect()
            };
            files
                .into_iter()
                .map(move |(path, summary)| (root, path, summary))
        });
        let report = self.scan(host, files, redactor)?;
        if let Err(error) = self.local_chats(redactor) {
            tracing::warn!(%error, "could not index saved chat threads");
        }
        Ok(report)
    }

    pub(crate) fn index_paths(
        &mut self,
        host: &Host,
        roots: &[Root],
        paths: &[PathBuf],
        redactor: &Redactor,
    ) -> Result<Report> {
        let files = paths
            .iter()
            .filter_map(|path| reported_file(roots, path))
            .map(|(root, path)| (root, path, None));
        self.scan(host, files, redactor)
    }

    fn scan<'a>(
        &mut self,
        host: &Host,
        files: impl Iterator<Item = (&'a Root, PathBuf, Option<antigravity::Summary>)>,
        redactor: &Redactor,
    ) -> Result<Report> {
        let mut batch = Batch::default();
        for (root, path, summary) in files {
            if self.stopped() {
                break;
            }
            batch.prepare_with_summary(self.store(), host, root, &path, redactor, summary)?;
            if batch.full() {
                batch.commit(self, host)?;
            }
        }
        batch.finish(self, host)
    }

    fn flush(&mut self, host: &Host, batch: Vec<PreparedUpdate>) -> Result<usize> {
        let host = host.clone();
        let commit = move |store: &mut Store| {
            store.apply_batch(batch.iter().map(|prepared| Update {
                host: &host,
                agent: prepared.agent,
                path: &prepared.path,
                previous: prepared.previous.as_ref(),
                cursor: &prepared.cursor,
                events: &prepared.events,
                usage: &prepared.usage,
                restart: prepared.restart,
            }))
        };
        match self {
            Self::Direct(store) => commit(store),
            Self::Writer {
                writer, cancelled, ..
            } => {
                // Settings may change while a scan waits behind other writes.
                let cancelled = cancelled.cloned();
                writer.write_low(move |store| {
                    if cancelled.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                        return Ok(0);
                    }
                    commit(store)
                })
            }
        }
    }
}

/// A session's id: the same for the same file of the same agent on the
/// same host, whichever Sheprd indexed it.
fn session_id(host_id: &str, agent: AgentKind, path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("{host_id}/{}/{stem}", agent.name()).as_bytes(),
    )
    .hyphenated()
    .to_string()
}

/// Whether `path`'s identity and length match the cursor, judged without
/// opening it. Only Unix can tell from a path alone; elsewhere it opens.
#[cfg(unix)]
fn stat_unchanged(path: &Path, unchanged: impl Fn(&str, u64) -> bool) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|stat| stat.is_file() && unchanged(&ident_of(&stat), stat.len()))
}

#[cfg(not(unix))]
fn stat_unchanged(_: &Path, _: impl Fn(&str, u64) -> bool) -> bool {
    false
}

#[cfg(unix)]
fn ident(_: &fs::File, metadata: &Metadata) -> String {
    ident_of(metadata)
}

#[cfg(unix)]
fn ident_of(metadata: &Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("{}:{}", metadata.dev(), metadata.ino())
}

/// The volume and NTFS file index, what an inode is on Unix. Not the
/// creation time: NTFS tunnelling gives a file written under a name just
/// deleted or renamed away that file's creation time, so an agent rewriting
/// a session in place would look unchanged.
#[cfg(windows)]
fn ident(file: &fs::File, _: &Metadata) -> String {
    winapi_util::file::information(file).map_or_else(
        |_| String::new(),
        |info| format!("{}:{}", info.volume_serial_number(), info.file_index()),
    )
}

#[cfg(not(any(unix, windows)))]
fn ident(_: &fs::File, metadata: &Metadata) -> String {
    metadata
        .created()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or_else(String::new, |time| time.as_nanos().to_string())
}

/// Collects `*.jsonl` files under `dir`, `depth` levels down, never
/// following links.
fn walk(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    if !open::directory(dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= MAX_FILES {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        // Claude keeps a session's subagent runs beside it; they belong to
        // the parent session's tool calls, not to sessions of their own.
        if kind.is_dir() && depth > 0 && entry.file_name() != "subagents" {
            walk(&path, depth - 1, files);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            files.push(path);
        }
    }
}
