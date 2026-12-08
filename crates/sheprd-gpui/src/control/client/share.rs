//! `sheprd share catalog` and `sheprd share dispatch`.
use super::{Context, Output, unexpected};
use crate::{
    cli::control::ShareCommand,
    control::protocol::{
        Request, Response,
        share::{Reply, ShareOp},
    },
};

pub(super) fn run(command: ShareCommand, context: &Context) -> crate::Result<Output> {
    let op = match command {
        ShareCommand::Catalog => ShareOp::Catalog,
        ShareCommand::Dispatch(request) => ShareOp::Dispatch(request),
    };
    match context.call(Request::Share, op)? {
        Response::Share {
            reply: Reply::Catalog { catalog },
        } => {
            let mut lines = Vec::new();
            for host in &catalog.hosts {
                let status = if host.online { "online" } else { "offline" };
                lines.push(format!(
                    "{} ({}, {}, {} projects, {} worktrees, {} agents)",
                    host.label,
                    host.id,
                    status,
                    host.projects.len(),
                    host.worktrees.len(),
                    host.agents.len()
                ));
            }
            if lines.is_empty() {
                lines.push("No hosts configured".to_owned());
            }
            Output::data(lines.join("\n"), &catalog)
        }
        Response::Share {
            reply: ref reply @ Reply::Dispatched { ref message, .. },
        } => Output::data(message.clone(), reply),
        other => Err(unexpected(other)),
    }
}
