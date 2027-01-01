//! Antigravity stores session identity outside its JSONL transcripts. Ask
//! its read-only catalog for the exact files instead of walking or watching
//! the entire brain directory (which also holds tools and subagents).
use super::{AgentKind, Cursor, MAX_FILES, PreparedUpdate, Root, open, session_id};
use crate::{Host, parse::bounded, redact::Redactor};
use rusqlite::{Connection, OpenFlags};
use std::{fs, path::PathBuf, time::Duration};

pub(crate) struct Summary {
    id: String,
    folder: String,
    title: String,
    updated: Option<i64>,
}

impl Summary {
    pub(super) fn refresh(
        self,
        host: &Host,
        path: &str,
        saved: Option<Cursor>,
        redactor: &Redactor,
    ) -> Option<PreparedUpdate> {
        let cursor = saved.filter(|cursor| cursor.counted)?;
        let before = cursor.parser.meta.clone();
        let mut update = PreparedUpdate {
            agent: AgentKind::Antigravity,
            path: path.to_owned(),
            previous: Some((cursor.ident.clone(), cursor.offset)),
            cursor,
            events: Vec::new(),
            usage: Vec::new(),
            restart: false,
        };
        self.apply(host, &mut update, redactor);
        (before != update.cursor.parser.meta).then_some(update)
    }

    pub(super) fn apply(self, host: &Host, update: &mut PreparedUpdate, redactor: &Redactor) {
        // Every log has the same basename, so key by the conversation ID.
        update.cursor.session_id =
            session_id(&host.id, update.agent, std::path::Path::new(&self.id));
        let meta = &mut update.cursor.parser.meta;
        meta.native_id = Some(self.id);
        meta.cwd = Some(self.folder);
        if !self.title.trim().is_empty() {
            meta.title = Some(bounded(&redactor.redact(&self.title), 160));
        }
        meta.updated_at = self.updated.max(meta.updated_at);
    }
}

pub(super) fn files(root: &Root) -> Vec<(PathBuf, Option<Summary>)> {
    let path = root.dir.join("conversation_summaries.db");
    if !open::directory(&root.dir) || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        return Vec::new();
    }
    match list(&path) {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                let file = root
                    .dir
                    .join("brain")
                    .join(&row.id)
                    .join(".system_generated/logs/transcript.jsonl");
                (file, Some(row))
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "Could not read Antigravity conversation summaries");
            Vec::new()
        }
    }
}

fn list(path: &std::path::Path) -> rusqlite::Result<Vec<Summary>> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_millis(250))?;
    db.pragma_update(None, "trusted_schema", false)?;
    let mut statement = db.prepare(
        "SELECT conversation_id, substr(workspace_uris,1,16384), substr(title,1,512), last_modified_time
         FROM conversation_summaries
         WHERE coalesce(parent_conversation_id,'') = '' AND step_count > 0
           AND length(conversation_id) = 36
         ORDER BY last_modified_time DESC LIMIT ?1"
    )?;
    let mut rows = statement.query([MAX_FILES as i64])?;
    let mut sessions = Vec::new();
    while let Some(row) = rows.next()? {
        let (Ok(id), Ok(uris)) = (row.get::<_, String>(0), row.get::<_, String>(1)) else {
            continue;
        };
        if uuid::Uuid::parse_str(&id).is_err() {
            continue;
        }
        let Ok(uris) = serde_json::from_str::<Vec<String>>(&uris) else {
            continue;
        };
        let Some(folder) = uris.iter().find_map(|uri| {
            let url = url::Url::parse(uri).ok()?;
            if url.scheme() != "file" || url.host_str().is_some() {
                return None;
            }
            url.to_file_path().ok()?.into_os_string().into_string().ok()
        }) else {
            continue;
        };
        let updated = row
            .get::<_, String>(3)
            .ok()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s.replacen(' ', "T", 1)).ok())
            .map(|at| at.timestamp_millis());
        sessions.push(Summary {
            id,
            folder,
            title: row.get(2).unwrap_or_default(),
            updated,
        });
    }
    Ok(sessions)
}
