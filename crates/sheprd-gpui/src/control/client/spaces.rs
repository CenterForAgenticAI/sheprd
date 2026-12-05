//! `space closed [list]` and `space closed forget`.
use super::{Context, Output, unexpected};
use crate::{
    cli::control::SpaceCommand,
    control::protocol::{
        Request, Response,
        work::{ClosedSpaceInfo, Reply, WorkOp},
    },
};

pub(super) fn space(command: SpaceCommand, context: &Context) -> crate::Result<Output> {
    let op = match command {
        SpaceCommand::ClosedList(filter) => WorkOp::ClosedList { filter },
        SpaceCommand::ClosedForget(forget) => WorkOp::ClosedForget(forget),
    };
    match context.call(Request::Work, op)? {
        Response::Work {
            reply:
                Reply::ClosedSpaces {
                    spaces,
                    forgotten,
                    dry_run,
                },
        } => {
            let json = serde_json::json!({
                "spaces": spaces,
                "forgotten": forgotten,
                "dry_run": dry_run,
            });
            let output = Output::data(describe(&spaces, forgotten, dry_run), &json)?;
            Ok(if spaces.is_empty() {
                output.nothing()
            } else {
                output
            })
        }
        response => Err(unexpected(response)),
    }
}

/// One line per closed space, tab-separated: ID, folder state, PR, branch,
/// label, and folder last, as it may hold anything. A forget heads them
/// with what it did.
pub(super) fn describe(spaces: &[ClosedSpaceInfo], forgotten: bool, dry_run: bool) -> String {
    let (count, plural) = (spaces.len(), if spaces.len() == 1 { "" } else { "s" });
    if spaces.is_empty() {
        return "No closed spaces matched".to_owned();
    }
    let head = if dry_run {
        Some(format!("Would forget {count} closed space{plural}:"))
    } else if forgotten {
        Some(format!(
            "Forgot {count} closed space{plural}; their folders were left as they are:"
        ))
    } else {
        None
    };
    head.into_iter()
        .chain(spaces.iter().map(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn line(space: &ClosedSpaceInfo) -> String {
    let folder = match space.exists {
        Some(true) => "exists",
        Some(false) => "gone",
        None => "unknown",
    };
    let pr = space.pr.as_ref().map_or_else(
        || "-".to_owned(),
        |pr| format!("#{} {}", pr.number, pr.state.to_lowercase()),
    );
    format!(
        "{}\t{folder}\t{pr}\t{}\t{}\t{}",
        space.id,
        space.branch.as_deref().unwrap_or("-"),
        space.label,
        space.path
    )
}

#[cfg(test)]
mod tests;
