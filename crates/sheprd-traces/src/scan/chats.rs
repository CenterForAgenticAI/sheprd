//! Import older Sheprd chats regardless of the provider's own file format.
//! Only the local app database sees this directory. Keep custom roots,
//! fixtures and other databases isolated from the user's conversations.
use super::Backend;
use crate::{ChatClose, Result, redact::Redactor};
use sheprd_chat_protocol::{
    continuation,
    thread::{self, Record, ThreadId, file::Contents},
};
use std::path::Path;

impl Backend<'_> {
    pub(super) fn local_chats(&mut self, redactor: &Redactor) -> Result<()> {
        if let Some(path) = crate::path()
            && self.store().connection.path().map(Path::new) == Some(path.as_path())
            && let Some(dir) = thread::threads_dir()
        {
            self.import_chats(&dir, redactor)?;
        }
        Ok(())
    }

    fn import_chats(&mut self, dir: &Path, redactor: &Redactor) -> Result<()> {
        let Ok(files) = std::fs::read_dir(dir) else {
            return Ok(());
        };
        // Each pass stops between bounded transcripts. The next scan skips
        // what we already have, even across an app restart.
        let mut remaining = super::CHUNK;
        let mut added = 0;
        for file in files.flatten() {
            if self.stopped() || remaining == 0 || added == 128 {
                break;
            }
            let path = file.path();
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<ThreadId>().ok())
            else {
                continue;
            };
            if thread::record_path(dir, &id) != path {
                continue;
            }
            let Ok(record) = Record::read(&path) else {
                continue;
            };
            let Some(segment) = record.thread.current() else {
                continue;
            };
            let Some(session) = &segment.session else {
                continue;
            };
            let Some(cwd) = record.cwd.to_str() else {
                continue;
            };
            if record.thread.id != id || continuation::path(dir, id).exists() {
                continue;
            }
            // Turns append to the transcript without touching the record.
            // Include length for appends within one filesystem clock tick
            // and mtime for rewrites. A later append will invalidate this
            // pre-read snapshot even if it races the import.
            let transcript = thread::transcript_path(dir, &id);
            let (modified, len) = match transcript.symlink_metadata() {
                Ok(meta) if meta.is_file() => (
                    meta.modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .unwrap_or_default(),
                    meta.len(),
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Default::default(), 0),
                _ => continue,
            };
            let revision = format!(
                "{}:{}:{}:{len}:{session}",
                segment.agent.name(),
                record.updated_ms,
                modified.as_nanos()
            );
            if self.store().imported_thread(id, &revision)? {
                continue;
            }
            let at = i64::try_from(modified.as_millis().max(u128::from(record.updated_ms)))
                .unwrap_or(i64::MAX);
            remaining = remaining.saturating_sub(len);
            let Ok(contents) = Contents::read(&transcript) else {
                continue;
            };
            let chat = ChatClose::from_entries(
                segment.agent,
                session,
                Some(cwd),
                Some(&record.title),
                &contents.entries,
            );
            let saved = chat.prepare(redactor, at);
            match self {
                Self::Direct(store) => saved.write(store, Some((id, &revision)))?,
                Self::Writer { writer, .. } => {
                    writer.write_low(move |store| saved.write(store, Some((id, &revision))))?
                }
            }
            added += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use sheprd_chat_protocol::{
        Agent, Entry, EntryId, EntryKind,
        thread::{Thread, file::Writer},
    };

    #[test]
    fn older_threads_are_discoverable_without_fabricating_a_close() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("threads");
        let id = ThreadId::random();
        let mut thread = Thread::new(id, Agent::Gemini);
        thread.opened("older");
        let record = Record {
            created_ms: 10,
            updated_ms: 22,
            cwd: temp.path().to_owned(),
            thread,
            title: "Original chat".into(),
        };
        record.write(&dir).unwrap();
        let mut writer = Writer::open(&dir, &id).unwrap();
        writer
            .append(&[&Entry {
                id: EntryId(1),
                kind: EntryKind::User {
                    text: "Find the windmill".into(),
                    guest: None,
                    files: 0,
                    note: None,
                },
            }])
            .unwrap();
        drop(writer);
        let mut store = Store::open(&temp.path().join("db/index")).unwrap();
        for _ in 0..2 {
            Backend::Direct(&mut store)
                .import_chats(&dir, &Redactor::new(None))
                .unwrap();
        }
        assert!(
            store
                .conversations(None, "", None, true, 10)
                .unwrap()
                .is_empty()
        );
        let rows = store
            .conversations(None, "windmill", None, false, 10)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].agent, Agent::Gemini);
        assert_eq!(rows[0].session, "older");
        let transcript = thread::transcript_path(&dir, &id);
        let mtime = transcript.metadata().unwrap().modified().unwrap();
        let millis = mtime
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        assert_eq!(rows[0].updated_at, Some(millis as i64));
        drop(store);

        // Normal turns append without rewriting the record. Even a filesystem
        // with coarse timestamps must notice the additional bytes.
        let mut writer = Writer::open(&dir, &id).unwrap();
        writer
            .append(&[&Entry {
                id: EntryId(2),
                kind: EntryKind::Agent {
                    text: "Newly added turbine".into(),
                },
            }])
            .unwrap();
        drop(writer);
        std::fs::File::options()
            .write(true)
            .open(&transcript)
            .unwrap()
            .set_modified(mtime)
            .unwrap();

        let mut store = Store::open(&temp.path().join("db/index")).unwrap();
        Backend::Direct(&mut store)
            .import_chats(&dir, &Redactor::new(None))
            .unwrap();
        let rows = store
            .conversations(None, "turbine", None, false, 10)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].messages, 2);
        assert!(rows[0].closed_at.is_none());
        let writes = store.connection.total_changes();
        Backend::Direct(&mut store)
            .import_chats(&dir, &Redactor::new(None))
            .unwrap();
        assert_eq!(store.connection.total_changes(), writes);
    }
}
