//! Import older Sheprd chats regardless of the provider's own file format.
//! Only the local app database sees this directory. Keep custom roots,
//! fixtures and other databases isolated from the user's conversations.
use super::Backend;
use crate::{ChatClose, Result, redact::Redactor};
use sheprd_chat_protocol::{
    EntryKind, continuation,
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
                "verified:{}:{}:{}:{len}:{session}",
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
            let Ok((mut contents, replayed)) = Contents::read_with_replay(&transcript) else {
                continue;
            };
            // A provider can flatten attachments and hidden instructions into
            // a replayed prompt. The record's title can be its first line.
            let mut title = Some(record.title.as_str());
            if !replayed.is_empty() {
                contents.entries.retain(|entry| {
                    let EntryKind::User { text, .. } = &entry.kind else {
                        return true;
                    };
                    if !replayed.contains(&entry.id) {
                        return true;
                    }
                    if title.is_some_and(|s| s == thread::title(text)) {
                        title = None;
                    }
                    false
                });
            }
            let mut chat = ChatClose::from_entries(
                segment.agent,
                session,
                Some(cwd),
                title,
                &contents.entries,
            );
            if !contents.trimmed.is_empty() || !replayed.is_empty() {
                chat.mark_omitted();
            }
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
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::Store;
    use sheprd_chat_protocol::{
        Agent, Entry, EntryId, SessionInfo, Transcript,
        thread::{Thread, file::Writer},
    };

    #[test]
    fn unverified_prompts_never_reach_search_or_handoff_even_on_close() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("threads");
        let id = ThreadId::random();
        let mut thread = Thread::new(id, Agent::Claude);
        thread.opened("resumed");
        let prompt = |id, text: &str| Entry {
            id: EntryId(id),
            kind: EntryKind::User {
                text: text.into(),
                files: 0,
                guest: None,
                note: None,
            },
        };
        let replay = prompt(1, "hiddenheader\nprivateattachment");
        let verified = prompt(2, "Visible windmill");
        Record {
            created_ms: 1,
            updated_ms: 2,
            cwd: tmp.path().into(),
            thread: thread.clone(),
            title: "hiddenheader".into(),
        }
        .write(&dir)
        .unwrap();
        Writer::open(&dir, &id)
            .unwrap()
            .append_with_replay(&[&replay, &verified], &[replay.id].into())
            .unwrap();
        let mut live = Transcript::new("Claude");
        live.thread = Some(thread);
        live.session = Some(SessionInfo {
            id: "resumed".into(),
            cwd: Some(tmp.path().to_string_lossy().into_owned()),
            title: Some("hiddenheader".into()),
            continued: None,
            can_steer: false,
            restored_entries: Default::default(),
        });
        live.entries = vec![replay, verified];
        let redact = Redactor::new(None);
        let mut store = Store::in_memory().unwrap();
        // Simulate a cache built before the importer used replay markers.
        // Its newer timestamp must not block a verified reimport.
        ChatClose::from_entries(
            Agent::Claude,
            "resumed",
            tmp.path().to_str(),
            None,
            &live.entries,
        )
        .prepare(&redact, i64::MAX - 2)
        .close(&mut store)
        .unwrap();
        let mut old = store
            .conversations(None, "privateattachment", None, false, 10)
            .unwrap()
            .pop()
            .unwrap();
        old.id = "chat:claude:resumed".into();
        store
            .connection
            .execute("UPDATE saved_chats SET id=?1", [&old.id])
            .unwrap();
        assert!(store.conversation_messages(&old).unwrap().0.is_empty());
        assert!(
            store
                .conversations(None, "privateattachment", None, false, 10)
                .unwrap()
                .is_empty()
        );

        for at in [i64::MAX - 1, i64::MAX] {
            ChatClose::capture(&live)
                .unwrap()
                .prepare(&redact, at)
                .close(&mut store)
                .unwrap();
            // The close can reach SQLite before the next transcript scan.
            assert!(
                store
                    .conversations(None, "hiddenheader", None, true, 10)
                    .unwrap()
                    .is_empty()
            );
            Backend::Direct(&mut store)
                .import_chats(&dir, &redact)
                .unwrap();
            for query in ["hiddenheader", "privateattachment"] {
                assert!(
                    store
                        .conversations(None, query, None, false, 10)
                        .unwrap()
                        .is_empty()
                );
            }
            let rows = store
                .conversations(None, "windmill", None, true, 10)
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].closed_at, Some(at));
            assert_eq!(rows[0].title.as_deref(), Some("Visible windmill"));
            let (messages, omitted) = store.conversation_messages(&rows[0]).unwrap();
            assert!(omitted);
            assert_eq!(messages.len(), 1);
            assert_eq!(messages[0].text, "Visible windmill");
        }
    }

    #[test]
    fn older_threads_are_discoverable_without_fabricating_a_close()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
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
        record.write(&dir)?;
        let mut writer = Writer::open(&dir, &id)?;
        writer.append(&[&Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "Find the windmill".into(),
                guest: None,
                files: 0,
                note: None,
            },
        }])?;
        drop(writer);
        let mut store = Store::open(&temp.path().join("db/index"))?;
        for _ in 0..2 {
            Backend::Direct(&mut store).import_chats(&dir, &Redactor::new(None))?;
        }
        assert!(store.conversations(None, "", None, true, 10)?.is_empty());
        let rows = store.conversations(None, "windmill", None, false, 10)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].agent, Agent::Gemini);
        assert_eq!(rows[0].session, "older");
        let transcript = thread::transcript_path(&dir, &id);
        let mtime = transcript.metadata()?.modified()?;
        let millis = mtime.duration_since(std::time::UNIX_EPOCH)?.as_millis();
        assert_eq!(rows[0].updated_at, Some(millis as i64));
        drop(store);

        // Normal turns append without rewriting the record. Even a filesystem
        // with coarse timestamps must notice the additional bytes.
        let mut writer = Writer::open(&dir, &id)?;
        writer.append(&[&Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "Newly added turbine".into(),
            },
        }])?;
        drop(writer);
        std::fs::File::options()
            .write(true)
            .open(&transcript)?
            .set_modified(mtime)?;

        let mut store = Store::open(&temp.path().join("db/index"))?;
        Backend::Direct(&mut store).import_chats(&dir, &Redactor::new(None))?;
        let rows = store.conversations(None, "turbine", None, false, 10)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].messages, 2);
        assert!(rows[0].closed_at.is_none());
        let writes = store.connection.total_changes();
        Backend::Direct(&mut store).import_chats(&dir, &Redactor::new(None))?;
        assert_eq!(store.connection.total_changes(), writes);
        Ok(())
    }
}
