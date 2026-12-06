//! `space closed [list]` and `space closed forget`.
use super::{Args, CliError, unknown};
use crate::{
    cli::args::utf8,
    control::protocol::work::{ClosedFilter, ClosedForget},
};

/// The most IDs one `forget` names: as many closed spaces as the app keeps.
const MAX_IDS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceCommand {
    /// The closed spaces the window's hosts keep.
    ClosedList(ClosedFilter),
    /// Forget closed spaces' reopen entries; never a folder.
    ClosedForget(ClosedForget),
}

pub(super) fn space(args: &mut Args) -> Result<SpaceCommand, CliError> {
    match args.verb() {
        Some(verb) if verb == "closed" => {}
        Some(verb) => return Err(unknown("space", verb)),
        None => {
            return Err(CliError::MissingArgument {
                command: "space",
                what: "closed",
            });
        }
    }
    // Options first, so their values are never taken for the verb or an ID.
    let filter = ClosedFilter {
        repo: args.option("--repo")?.map(absolute).transpose()?,
        gone: args.flag("--gone"),
        merged: args.flag("--merged"),
    };
    let all = args.flag("--all");
    let dry_run = args.flag("--dry-run");
    let forget = match args.positional() {
        None => false,
        Some(verb) if verb == "list" => false,
        Some(verb) if verb == "forget" => true,
        Some(verb) => return Err(unknown("space closed", verb)),
    };
    if !forget {
        if all {
            return Err(CliError::Conflicting("--all", "list"));
        }
        if dry_run {
            return Err(CliError::Conflicting("--dry-run", "list"));
        }
        return Ok(SpaceCommand::ClosedList(filter));
    }
    let mut ids = Vec::new();
    while let Some(id) = args.positional() {
        if ids.len() == MAX_IDS {
            return Err(CliError::InvalidValue("ID: at most 128"));
        }
        ids.push(utf8(id)?);
    }
    if !ids.is_empty() && (all || !filter.is_empty()) {
        return Err(CliError::Conflicting(
            "ID",
            "--gone, --merged, --repo, or --all",
        ));
    }
    if all && !filter.is_empty() {
        return Err(CliError::Conflicting(
            "--all",
            "--gone, --merged, or --repo",
        ));
    }
    if ids.is_empty() && filter.is_empty() && !all {
        return Err(CliError::MissingArgument {
            command: "space closed forget",
            what: "ID..., --gone, --merged, --repo PATH, or --all",
        });
    }
    Ok(SpaceCommand::ClosedForget(ClosedForget {
        ids,
        filter,
        all,
        dry_run,
    }))
}

/// `--repo PATH` made absolute against the current directory, as the app
/// compares it with the absolute folders it keeps.
fn absolute(path: std::ffi::OsString) -> Result<String, CliError> {
    let path =
        std::path::absolute(&path).map_err(|_| CliError::InvalidValue("--repo: no such path"))?;
    utf8(path.into_os_string())
}
