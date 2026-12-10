//! Filling a new library from the chat threads this host kept before it
//! existed. A thread's entries carry no time of their own, only the end of
//! each turn does, so an item takes the end of the turn it was sent in.
//! What a message linked and has since been deleted is left out.
use std::{
    path::Path,
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    Author as Sender, EntryKind,
    thread::{self, Record, file::Contents},
};

use crate::{Host, Library, New, Result, capture::Chat};

/// Imports the threads in `dir`, newest first, once per library; how many
/// items it added. It stops between threads once `limit` has passed, and the
/// next call goes on from there, so one that was cut short loses nothing. A
/// thread that cannot be read is skipped.
pub fn threads(
    library: &mut Library,
    host: &Host,
    dir: &Path,
    limit: Option<Duration>,
    repository: impl Fn(&Path) -> Option<String>,
    keep: impl Fn(&str) -> bool,
) -> Result<usize> {
    let Some(from) = library.import_from()? else {
        return Ok(0);
    };
    let deadline = limit.map(|limit| Instant::now() + limit);
    let mut records: Vec<Record> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .filter_map(|path| Record::read(&path).ok())
        .collect();
    records.sort_by_key(|record| std::cmp::Reverse(record.updated_ms));
    let written = |record: &Record| i64::try_from(record.updated_ms).unwrap_or(i64::MAX);
    records.retain(|record| written(record) < from);
    let mut added = 0;
    for (index, record) in records.iter().enumerate() {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(added);
        }
        let contents =
            Contents::read(&thread::transcript_path(dir, &record.thread.id)).unwrap_or_default();
        for new in items(record, &contents, repository(&record.cwd), &keep) {
            // One item that cannot be copied leaves the rest to import.
            added += usize::from(library.record(host, new).is_ok());
        }
        // Threads written in the same moment are only passed together.
        let next = records.get(index + 1).map(written);
        if next.is_none_or(|next| next < written(record)) {
            library.imported(Some(written(record)))?;
        }
    }
    library.imported(None)?;
    Ok(added)
}

fn items(
    record: &Record,
    contents: &Contents,
    repository: Option<String>,
    keep: &impl Fn(&str) -> bool,
) -> Vec<New> {
    let mut items: Vec<New> = Vec::new();
    // Items before this index have their turn's time.
    let mut timed = 0;
    let mut last = i64::try_from(record.created_ms).unwrap_or(i64::MAX);
    let mut prompt = None;
    for entry in &contents.entries {
        // The agent holding the conversation when the entry was made.
        let agent = record
            .thread
            .segments
            .iter()
            .rev()
            .find(|segment| segment.after.is_none_or(|after| entry.id > after))
            .map(|segment| segment.agent.name().to_owned())
            .unwrap_or_default();
        let chat = Chat {
            agent,
            cwd: record.cwd.clone(),
            pane: None,
            repository: repository.clone(),
            session: record.thread.id.to_string(),
            title: record.title.clone(),
        };
        match &entry.kind {
            EntryKind::User { text, .. } => prompt = Some(text.as_str()),
            EntryKind::Agent { text } => items.extend(chat.message(text, entry.id.0, 0, keep)),
            EntryKind::Image {
                author,
                image,
                caption,
            } => items.extend(chat.picture(
                *author,
                image,
                caption.as_deref(),
                prompt.filter(|_| *author == Sender::User),
                entry.id.0,
                0,
            )),
            EntryKind::Turn(turn) => {
                if let Some(ended) = turn.ended_ms.and_then(|ended| i64::try_from(ended).ok()) {
                    last = ended;
                }
                for item in &mut items[timed..] {
                    item.at = last;
                }
                timed = items.len();
            }
            _ => {}
        }
    }
    // A turn that never ended takes the time of the one before it.
    for item in &mut items[timed..] {
        item.at = last;
    }
    items
}
