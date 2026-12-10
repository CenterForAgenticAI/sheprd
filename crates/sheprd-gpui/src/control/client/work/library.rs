//! `library`, run in this process against this computer's library, so
//! Sheprd need not run. Items from connected machines are those Sheprd
//! last read.
use super::super::{Context, Output};
use crate::{
    cli::control::LibraryCommand,
    control::{Error as ControlError, ErrorCode},
};
use sheprd_library::{Error, Item, Library, Listing};
use std::path::Path;

fn failed(error: Error) -> crate::Error {
    let code = match error {
        Error::NotFound | Error::Gone => ErrorCode::NotFound,
        Error::OnHost { .. } => ErrorCode::InvalidRequest,
        _ => ErrorCode::Failed,
    };
    ControlError::Rejected {
        code,
        message: error.to_string(),
    }
    .into()
}

pub(in crate::control::client) fn library(
    command: LibraryCommand,
    _: &Context,
) -> crate::Result<Output> {
    let path = sheprd_library::path().ok_or_else(|| failed(Error::NoStateDirectory))?;
    run_at(&path, command)
}

/// One item on one line: when, what, its address or file, and its chat.
fn describe(item: &Item) -> String {
    let when = chrono::DateTime::from_timestamp_millis(item.at)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
        .format("%Y-%m-%d %H:%M");
    let safe = |text: &str| crate::notifications::safe_text(text, 200);
    let link = item
        .url
        .as_deref()
        .filter(|url| *url != item.label())
        .map(|url| format!("  {}", safe(url)))
        .unwrap_or_default();
    format!(
        "{}  {when}  {:<6}  {}{link}  ({} · {})",
        item.id,
        item.kind.name(),
        safe(item.label()),
        safe(&item.source.chat),
        safe(&item.host.label),
    )
}

pub(super) fn run_at(path: &Path, command: LibraryCommand) -> crate::Result<Output> {
    let library = Library::open_read_only(path).map_err(failed)?;
    match command {
        LibraryCommand::List { filter, limit } => {
            let listing = match &library {
                Some(library) => library.listing(&filter, limit).map_err(failed)?,
                None => Listing::default(),
            };
            if listing.items.is_empty() {
                return Ok(Output::data("Nothing in the library matches", &listing)?.nothing());
            }
            let lines: Vec<String> = listing.items.iter().map(describe).collect();
            Output::data(lines.join("\n"), &listing)
        }
        LibraryCommand::Path { id } => {
            let (item, file) = library
                .ok_or_else(|| failed(Error::NotFound))?
                .file(id)
                .map_err(failed)?;
            let json = serde_json::json!({ "item": item, "path": file });
            Output::data(file.display().to_string(), &json)
        }
    }
}
