//! Private local MP4 library. Only the local UI and CLI read it. The index
//! contains labels and seek offsets. Exported movies contain only video.
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;
use sheprd_machine_screen::{MAX_STREAM_JPEG_BYTES, validate_jpeg_dimensions};
use sheprd_remote_control::recording::HEADER_LEN;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};

pub const FILE_NAME: &str = "machine-recordings";
const MAX_SESSIONS: usize = 100;
const MAX_FRAMES: usize = 15 * 600 + 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    pub machine: String,
    pub agent: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub frames: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub at_ms: u64,
    offset: u64,
    len: u32,
}

fn invalid() -> Error {
    Error::InvalidRequest("Invalid recording".into())
}

fn check(jpeg: &[u8]) -> Result<(u32, u32)> {
    if jpeg.len() > MAX_STREAM_JPEG_BYTES || !jpeg.ends_with(&[255, 217]) {
        return Err(invalid());
    }
    validate_jpeg_dimensions(jpeg, (1920, 1080)).ok_or_else(invalid)
}

fn open(root: &Path, flags: OpenFlags) -> Result<Connection> {
    let db = Connection::open_with_flags(
        below_links(root)?.join("index.sqlite3"),
        flags | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON;")?;
    Ok(db)
}

/// `root` with the folders above it resolved. SQLite refuses a link anywhere
/// in a path, but only the library and its files must not be one: a home, or
/// the macOS temporary folder, may sit behind a link.
#[cfg(unix)]
fn below_links(root: &Path) -> Result<PathBuf> {
    Ok(match (root.parent(), root.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => {
            parent.canonicalize()?.join(name)
        }
        _ => root.to_owned(),
    })
}

/// SQLite checks no links here.
#[cfg(not(unix))]
fn below_links(root: &Path) -> Result<PathBuf> {
    Ok(root.to_owned())
}

pub fn movie_path(root: &Path, id: &str) -> Result<PathBuf> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(root.join(format!("{id}.mp4")))
}

/// Newest finished videos first. Reading an empty library never creates it.
pub fn list(root: &Path) -> Result<Vec<Session>> {
    if !root.join("index.sqlite3").try_exists()? {
        return Ok(Vec::new());
    }
    let db = open(root, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "SELECT id, machine, agent, start_ms, end_ms, length(samples)/8
         FROM movies WHERE bytes IS NOT NULL ORDER BY end_ms DESC, rowid DESC LIMIT ?1",
    )?;
    let rows = query.query_map([MAX_SESSIONS as i64], |row| {
        Ok(Session {
            id: row.get(0)?,
            machine: row.get(1)?,
            agent: row.get(2)?,
            start_ms: row.get::<_, i64>(3)?.cast_unsigned(),
            end_ms: row.get::<_, i64>(4)?.cast_unsigned(),
            frames: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The same (time in 60ths, length) pairs used to build the MP4 sample tables.
pub fn positions(root: &Path, session: &str) -> Result<Vec<Position>> {
    let db = open(root, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let data: Vec<u8> = db.query_row(
        "SELECT samples FROM movies WHERE id=?1 AND length(samples)<=?2",
        params![session, (MAX_FRAMES * 8) as i64],
        |row| row.get(0),
    )?;
    let mut offset = u64::from(HEADER_LEN);
    let mut positions = Vec::new();
    let (pairs, tail) = data.as_chunks::<8>();
    if !tail.is_empty() {
        return Err(invalid());
    }
    for pair in pairs {
        let tick = u32::from_be_bytes(pair[..4].try_into().map_err(|_| invalid())?);
        let len = u32::from_be_bytes(pair[4..].try_into().map_err(|_| invalid())?);
        let at_ms = u64::from(tick) * 1000 / 60;
        if len == 0
            || len as usize > MAX_STREAM_JPEG_BYTES
            || positions
                .last()
                .is_some_and(|p: &Position| p.at_ms >= at_ms)
        {
            return Err(invalid());
        }
        positions.push(Position { at_ms, offset, len });
        offset += u64::from(len);
    }
    Ok(positions)
}

pub fn frame(root: &Path, session: &str, position: Position) -> Result<Vec<u8>> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = opts.open(movie_path(root, session)?)?;
    file.seek(SeekFrom::Start(position.offset))?;
    let mut jpeg = vec![0; position.len as usize];
    file.read_exact(&mut jpeg)?;
    check(&jpeg)?;
    Ok(jpeg)
}

pub fn delete(root: &Path, session: &str) -> Result<()> {
    let db = open(root, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    remove(&db, root, session)
}

fn remove(db: &Connection, root: &Path, id: &str) -> Result<()> {
    let path = movie_path(root, id)?;
    for file in [path.with_extension("part"), path] {
        match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    db.execute("DELETE FROM movies WHERE id=?1", [id])?;
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux", test))]
pub(crate) mod writer {
    use super::*;
    use sheprd_remote_control::recording::parts;
    use std::{
        fs::File,
        io::Write,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    pub(crate) struct Writer {
        root: PathBuf,
        db: Connection,
        _exclusive: File,
        limit: u64,
    }

    pub(crate) struct Movie {
        id: String,
        out: File,
        start: Instant,
        start_ms: u64,
        size: (u32, u32),
        bytes: usize,
        samples: Vec<(u32, u32)>,
    }

    impl Movie {
        fn tick(&self, now: Instant) -> u32 {
            (now.saturating_duration_since(self.start).as_micros() * 60 / 1_000_000).min(600 * 60)
                as u32
        }

        pub(crate) fn elapsed(&self, now: Instant) -> bool {
            self.tick(now) >= 600 * 60
        }

        fn full(&self, now: Instant, size: (u32, u32), len: usize) -> bool {
            self.size != size
                || self.bytes + len > 64 << 20
                || self.elapsed(now)
                || self.samples.len() >= MAX_FRAMES
        }
    }

    impl Writer {
        pub(crate) fn new(root: &Path, limit: u64) -> Result<Self> {
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(root)
            };
            #[cfg(not(unix))]
            let created = fs::create_dir(root);
            match created {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
            let meta = root.symlink_metadata()?;
            if !meta.is_dir() {
                return Err(invalid());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o077 != 0 {
                    return Err(invalid());
                }
            }
            // Another broker with a different socket may share the settings path.
            // Never recover or prune its in-progress files.
            let exclusive = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(root.join("writer.lock"))?;
            exclusive.try_lock().map_err(std::io::Error::from)?;
            let db = open(
                root,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
            )?;
            db.execute_batch(
                "PRAGMA auto_vacuum=FULL;
                 CREATE TABLE IF NOT EXISTS movies (
                   id TEXT PRIMARY KEY, machine TEXT NOT NULL, agent TEXT NOT NULL,
                   start_ms INTEGER NOT NULL, end_ms INTEGER, bytes INTEGER, samples BLOB
                 );",
            )?;
            // A killed broker can leave an unfinished mdat. Only touch files
            // for which this library actually has a reservation.
            let mut query = db.prepare("SELECT id FROM movies WHERE bytes IS NULL")?;
            let partials = query
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(query);
            for id in partials {
                remove(&db, root, &id)?;
            }
            let writer = Self {
                root: root.to_owned(),
                db,
                _exclusive: exclusive,
                limit,
            };
            writer.prune()?;
            Ok(writer)
        }

        pub(crate) fn set_limit(&mut self, limit: u64) -> Result<()> {
            if self.limit != limit {
                self.limit = limit;
                self.prune()?;
            }
            Ok(())
        }

        fn begin(
            &self,
            machine: &str,
            agent: &str,
            size: (u32, u32),
            now: Instant,
        ) -> Result<Movie> {
            let id = crate::engine::random_hex(16)?;
            let start_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let path = movie_path(&self.root, &id)?.with_extension("part");
            let mut out = opts.open(&path)?;
            if let Err(e) = self.db.execute(
                "INSERT INTO movies(id,machine,agent,start_ms) VALUES (?1,?2,?3,?4)",
                params![id, machine, agent, start_ms.cast_signed()],
            ) {
                let _ = fs::remove_file(path);
                return Err(e.into());
            }
            if let Err(error) = out.write_all(&[0; HEADER_LEN as usize]) {
                let _ = remove(&self.db, &self.root, &id);
                return Err(error.into());
            }
            Ok(Movie {
                id,
                out,
                start: now,
                start_ms,
                size,
                bytes: 0,
                samples: Vec::new(),
            })
        }

        pub(crate) fn save(
            &self,
            movie: &mut Option<Movie>,
            machine: &str,
            agent: &str,
            now: Instant,
            jpeg: &[u8],
        ) -> Result<()> {
            let size = check(jpeg)?;
            if movie
                .as_ref()
                .is_some_and(|m| m.full(now, size, jpeg.len()))
            {
                self.finish(movie, now)?;
            }
            let m = match movie {
                Some(m) => m,
                None => movie.insert(self.begin(machine, agent, size, now)?),
            };
            let tick = m.tick(now);
            if m.samples.last().is_some_and(|s| s.0 >= tick) {
                return Ok(());
            }
            if let Err(e) = m.out.write_all(jpeg) {
                let _ = remove(&self.db, &self.root, &m.id);
                *movie = None;
                return Err(e.into());
            }
            m.samples.push((tick, jpeg.len() as u32));
            m.bytes += jpeg.len();
            Ok(())
        }

        pub(crate) fn finish(&self, movie: &mut Option<Movie>, now: Instant) -> Result<()> {
            let Some(mut m) = movie.take() else {
                return Ok(());
            };
            let end = m.tick(now).max(m.samples.last().map_or(1, |s| s.0 + 1));
            let result = (|| -> Result<()> {
                let parts = parts(&m.samples, end, m.size).ok_or_else(invalid)?;
                m.out.write_all(&parts.index)?;
                m.out.rewind()?;
                m.out.write_all(&parts.header)?;
                m.out.flush()?;
                let path = movie_path(&self.root, &m.id)?;
                fs::rename(path.with_extension("part"), path)?;
                let index: Vec<u8> = m
                    .samples
                    .iter()
                    .flat_map(|(tick, len)| tick.to_be_bytes().into_iter().chain(len.to_be_bytes()))
                    .collect();
                self.db.execute(
                    "UPDATE movies SET end_ms=?2,bytes=?3,samples=?4 WHERE id=?1",
                    params![
                        m.id,
                        (m.start_ms + u64::from(end) * 1000 / 60).cast_signed(),
                        m.out.metadata()?.len().cast_signed(),
                        index
                    ],
                )?;
                Ok(())
            })();
            if result.is_err() {
                let _ = remove(&self.db, &self.root, &m.id);
            }
            result?;
            self.prune()
        }

        fn prune(&self) -> Result<()> {
            let mut query = self.db.prepare(
                "SELECT id,bytes FROM movies WHERE bytes IS NOT NULL ORDER BY end_ms DESC,rowid DESC",
            )?;
            let rows = query
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?.cast_unsigned()))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut total = 0u64;
            for (i, (id, len)) in rows.into_iter().enumerate() {
                total = total.saturating_add(len);
                if i >= MAX_SESSIONS || total > self.limit {
                    remove(&self.db, &self.root, &id)?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
