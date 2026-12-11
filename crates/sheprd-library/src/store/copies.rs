//! The copies beside the database: one file per content, named by its hash,
//! so the same picture sent in ten chats is stored once.
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use sha2::{Digest as _, Sha256};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};
use uuid::Uuid;

use super::{Library, MAX_COPY, hex, modified, next};
use crate::{Error, Item, Purged, Result};

/// Which copies a purge removes: those of items sent before this time.
const OLD: &str = "copied = 1 AND at < ?1";

pub(super) fn dir(database: &Path) -> PathBuf {
    database.with_file_name("copies")
}

fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// A plain file name for `item`: its own, or its caption with the extension
/// its type has.
fn file_name(item: &Item) -> String {
    let extension = match item.mime.as_deref() {
        Some("image/gif") => ".gif",
        Some("image/jpeg") => ".jpg",
        Some("image/png") => ".png",
        Some("image/webp") => ".webp",
        Some("text/html") => ".html",
        _ => "",
    };
    let (name, extension) = match &item.name {
        Some(name) => (name.as_str(), ""),
        None => (item.label(), extension),
    };
    let plain: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || "/\\:*?\"<>|".contains(ch) {
                '-'
            } else {
                ch
            }
        })
        .take(80)
        .collect();
    let plain = plain.trim().trim_start_matches('.');
    format!(
        "{}{extension}",
        if plain.is_empty() { "item" } else { plain }
    )
}

impl Library {
    fn copy_path(&self, sha: &str) -> PathBuf {
        self.copies.join(sha)
    }

    /// Writes `bytes` under their hash, whole or not at all.
    pub(super) fn write_copy(&self, sha: &str, bytes: &[u8]) -> Result<()> {
        let path = self.copy_path(sha);
        if fs::metadata(&path).is_ok_and(|meta| meta.len() == bytes.len() as u64) {
            // Written anew as far as a sweep can tell, as the item that uses
            // it again is not recorded yet.
            let _ = fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(std::time::SystemTime::now()));
            return Ok(());
        }
        let failed = |source| Error::Io {
            path: path.clone(),
            source,
        };
        private_dir(&self.copies).map_err(failed)?;
        let temporary = self.copies.join(format!(".{}", Uuid::new_v4()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options
            .open(&temporary)
            .and_then(|mut file| io::Write::write_all(&mut file, bytes))
            .and_then(|()| fs::rename(&temporary, &path));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written.map_err(failed)
    }

    /// The file holding item `id` here: its copy, or on its own computer
    /// the original while it is as it was when sent.
    pub fn file(&self, id: Uuid) -> Result<(Item, PathBuf)> {
        let item = self.get(id)?.ok_or(Error::NotFound)?;
        type Local = (bool, bool, Option<i64>, Option<i64>);
        let (own, copied, size, time): Local = self.connection.query_row(
            "SELECT own, copied, size, modified FROM items WHERE id = ?1",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        if copied
            && let Some(path) = item.sha.as_deref().map(|sha| self.copy_path(sha))
            && path.is_file()
        {
            return Ok((item, path));
        }
        if own
            && let Some(path) = item.path.as_deref().map(PathBuf::from)
            && let Ok(meta) = fs::metadata(&path)
            && meta.is_file()
            && i64::try_from(meta.len()).ok() == size
            && time.is_some()
            && modified(&meta) == time
        {
            return Ok((item, path));
        }
        Err(if own || !item.kept {
            Error::Gone
        } else {
            Error::OnHost {
                host: item.host.label,
            }
        })
    }

    /// Item `id`'s file under a name another program can open: the original
    /// on its own computer, or a second copy, so editing that one leaves the
    /// library's alone.
    pub fn named_file(&self, id: Uuid) -> Result<PathBuf> {
        let (item, path) = self.file(id)?;
        let Some(sha) = item
            .sha
            .as_deref()
            .filter(|sha| path == self.copy_path(sha))
        else {
            return Ok(path);
        };
        let dir = self.named.join(sha);
        let named = dir.join(file_name(&item));
        let failed = |source| Error::Io {
            path: named.clone(),
            source,
        };
        private_dir(&dir).map_err(failed)?;
        fs::copy(&path, &named).map_err(failed)?;
        self.bound_opened(sha, super::MAX_OPENED);
        Ok(named)
    }

    /// Deletes the opened copies made longest ago while they take more than
    /// `max`, but never the one for `sha`, which is being opened.
    fn bound_opened(&self, sha: &str, max: u64) {
        let mut opened: Vec<(i64, u64, PathBuf)> = fs::read_dir(&self.named)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|dir| dir.file_name() != sha)
            .map(|dir| {
                let files = fs::read_dir(dir.path()).into_iter().flatten().flatten();
                let (at, size) = files.filter_map(|file| file.metadata().ok()).fold(
                    (0, 0),
                    |(at, size), meta| {
                        (
                            at.max(modified(&meta).unwrap_or_default()),
                            size + meta.len(),
                        )
                    },
                );
                (at, size, dir.path())
            })
            .collect();
        opened.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
        let mut total = 0;
        for (_, size, dir) in opened {
            total += size;
            if total > max {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    /// Keeps the content of item `id`, fetched from its own computer. It
    /// must be what that computer said it is.
    pub fn add_copy(&mut self, id: Uuid, bytes: &[u8]) -> Result<PathBuf> {
        let item = self.get(id)?.ok_or(Error::NotFound)?;
        let sha = hex(&Sha256::digest(bytes));
        if bytes.len() as u64 > MAX_COPY || item.sha.as_deref() != Some(&sha) {
            return Err(Error::InvalidItem);
        }
        self.write_copy(&sha, bytes)?;
        self.connection.execute(
            "UPDATE items SET copied = 1 WHERE id = ?1",
            [id.to_string()],
        )?;
        self.evict(super::MAX_COPIES)?;
        Ok(self.copy_path(&sha))
    }

    /// What the copies take.
    pub fn stored(&self) -> Result<Purged> {
        self.measure("copied = 1 OR copied = ?1", 1)
    }

    /// What [`Self::purge`] would remove now. A copy that a newer item
    /// shares stays.
    pub fn purgeable(&self, before: i64) -> Result<Purged> {
        self.measure(
            &format!(
                "{OLD} AND sha NOT IN (SELECT sha FROM items WHERE copied = 1 AND at >= ?1 \
                 AND sha IS NOT NULL)"
            ),
            before,
        )
    }

    fn measure(&self, condition: &str, value: i64) -> Result<Purged> {
        let (files, bytes): (i64, i64) = self.connection.query_row(
            &format!(
                "SELECT count(*), ifnull(sum(size), 0) FROM \
                 (SELECT sha, max(size) AS size FROM items WHERE ({condition}) GROUP BY sha)"
            ),
            [value],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Purged {
            files: u64::try_from(files).unwrap_or_default(),
            bytes: u64::try_from(bytes).unwrap_or_default(),
        })
    }

    /// Removes the copies of everything sent before `before`. The items
    /// stay listed, with their captions and thumbnails.
    pub fn purge(&mut self, before: i64) -> Result<Purged> {
        let purged = self.purgeable(before)?;
        self.forget(before)?;
        self.sweep()?;
        Ok(purged)
    }

    /// Marks the copies of items before `before` removed, telling readers.
    fn forget(&mut self, before: i64) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids: Vec<(String, bool)> = {
            let mut statement =
                transaction.prepare(&format!("SELECT id, own FROM items WHERE {OLD}"))?;
            let rows = statement.query_map([before], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (id, own) in ids {
            let seq = next(&transaction)?;
            if own {
                transaction.execute(
                    "UPDATE items SET copied = 0, kept = 0, seq = ?2, \
                     version = max(version + 1, ?3) WHERE id = ?1",
                    params![id, seq, super::now_ms()],
                )?;
            } else {
                // Its own computer may still keep it.
                transaction.execute(
                    "UPDATE items SET copied = 0, seq = ?2 WHERE id = ?1",
                    params![id, seq],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Deletes the files no item uses. One written moments ago may belong to
    /// an item another process is still recording, so it is left.
    pub(super) fn sweep(&self) -> Result<()> {
        let used: HashSet<String> = {
            let mut statement = self
                .connection
                .prepare("SELECT DISTINCT sha FROM items WHERE copied = 1 AND sha IS NOT NULL")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let Ok(files) = fs::read_dir(&self.copies) else {
            return Ok(());
        };
        for file in files.flatten() {
            let settled = file
                .metadata()
                .ok()
                .and_then(|meta| modified(&meta))
                .is_none_or(|at| super::now_ms() - at > self.settle_ms());
            let name = file.file_name();
            if settled && !name.to_str().is_some_and(|name| used.contains(name)) {
                let _ = fs::remove_file(file.path());
            }
        }
        for dir in fs::read_dir(&self.named).into_iter().flatten().flatten() {
            let name = dir.file_name();
            if !name.to_str().is_some_and(|name| used.contains(name)) {
                let _ = fs::remove_dir_all(dir.path());
            }
        }
        Ok(())
    }

    /// How old an unused file must be before it is deleted.
    fn settle_ms(&self) -> i64 {
        if cfg!(test) { -1 } else { 60_000 }
    }

    #[cfg(test)]
    pub(crate) fn evict_to(&mut self, max: u64) {
        #[allow(clippy::unwrap_used)]
        self.evict(max).unwrap();
    }

    #[cfg(test)]
    pub(crate) fn bound_opened_to(&self, sha: &str, max: u64) {
        self.bound_opened(sha, max);
    }

    /// Removes the oldest copies while they take more than `max`, down to a
    /// tenth below it, so this stays rare.
    pub(super) fn evict(&mut self, max: u64) -> Result<()> {
        let stored = self.stored()?.bytes;
        if stored <= max {
            return Ok(());
        }
        let excess = i64::try_from(stored - max / 10 * 9).unwrap_or(i64::MAX);
        let before: Option<i64> = self
            .connection
            .query_row(
                // A copy goes only with the last item that shares it.
                "SELECT at FROM (SELECT at, sum(size) OVER (ORDER BY at, sha) AS total FROM \
                 (SELECT sha, max(at) AS at, max(size) AS size FROM items WHERE copied = 1 \
                 GROUP BY sha)) WHERE total >= ?1 ORDER BY at LIMIT 1",
                [excess],
                |row| row.get(0),
            )
            .optional()?;
        // Everything up to and including the item that frees enough.
        self.purge(before.map_or(i64::MAX, |at| at.saturating_add(1)))?;
        Ok(())
    }
}
