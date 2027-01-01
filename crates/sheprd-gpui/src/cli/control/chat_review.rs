//! `chat review`: list, publish, resolve, or clear worktree-scoped agent review
//! reports merged into the right sidebar's Review issues section.

use super::unknown;
use crate::cli::{CliError, args::Args};
use sheprd_chat_protocol::ReviewStatus;

const DEFAULT_REPORT_ID: &str = "code-review";

/// Which worktree's agent review reports a `chat review` command addresses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewTarget {
    /// A chat pane or endpoint id in the worktree; else the caller's own chat
    /// or current working directory.
    pub pane: Option<String>,
    /// A folder in the worktree, which needs no chat or app running.
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatReviewCommand {
    List {
        target: ReviewTarget,
    },
    /// Publish or replace a review report from JSON, `-` (stdin), or `@FILE`.
    Publish {
        source: String,
        target: ReviewTarget,
    },
    /// Mark one finding `resolved` (default) or `open` (`--reopen`).
    Resolve {
        report_id: String,
        finding_id: String,
        status: ReviewStatus,
        target: ReviewTarget,
    },
    /// Remove one report by id, or all reports when `id` is `None` (`--all`).
    Clear {
        id: Option<String>,
        target: ReviewTarget,
    },
}

pub(super) fn review(args: &mut Args) -> Result<ChatReviewCommand, CliError> {
    let target = target(args)?;
    let reopen = args.flag("--reopen");
    let all = args.flag("--all");
    let verb = args.verb();
    match verb.as_ref().map(|verb| verb.to_str()) {
        None | Some(Some("list")) => {
            if reopen {
                return Err(CliError::Conflicting("chat review list", "--reopen"));
            }
            if all {
                return Err(CliError::Conflicting("chat review list", "--all"));
            }
            Ok(ChatReviewCommand::List { target })
        }
        Some(Some("publish" | "add" | "set")) => {
            if reopen {
                return Err(CliError::Conflicting("chat review publish", "--reopen"));
            }
            if all {
                return Err(CliError::Conflicting("chat review publish", "--all"));
            }
            let source = args.required_text("review JSON, `-` for stdin, or `@FILE`")?;
            Ok(ChatReviewCommand::Publish { source, target })
        }
        Some(Some("resolve" | "reopen")) => {
            if all {
                return Err(CliError::Conflicting("chat review resolve", "--all"));
            }
            let is_reopen = reopen || verb.as_ref().and_then(|v| v.to_str()) == Some("reopen");
            let first = args.required_text("a finding id (or REPORT_ID FINDING_ID)")?;
            let (report_id, finding_id) = match args.optional_text()? {
                Some(second) => (first, second),
                None => (DEFAULT_REPORT_ID.to_owned(), first),
            };
            if !sheprd_chat_protocol::rail::valid_id(&report_id) {
                return Err(CliError::InvalidValue("REPORT_ID"));
            }
            if !sheprd_chat_protocol::rail::valid_id(&finding_id) {
                return Err(CliError::InvalidValue("FINDING_ID"));
            }
            Ok(ChatReviewCommand::Resolve {
                report_id,
                finding_id,
                status: if is_reopen {
                    ReviewStatus::Open
                } else {
                    ReviewStatus::Resolved
                },
                target,
            })
        }
        Some(Some("clear" | "remove" | "rm")) => {
            if reopen {
                return Err(CliError::Conflicting("chat review clear", "--reopen"));
            }
            let id = args.optional_text()?;
            if all && id.is_some() {
                return Err(CliError::Conflicting(
                    "chat review clear --all",
                    "REPORT_ID",
                ));
            }
            let id = if all {
                None
            } else {
                let id = id.unwrap_or_else(|| DEFAULT_REPORT_ID.to_owned());
                if !sheprd_chat_protocol::rail::valid_id(&id) {
                    return Err(CliError::InvalidValue("REPORT_ID"));
                }
                Some(id)
            };
            Ok(ChatReviewCommand::Clear { id, target })
        }
        Some(_) => Err(unknown("chat review", verb.unwrap_or_default())),
    }
}

fn target(args: &mut Args) -> Result<ReviewTarget, CliError> {
    let pane = args.text_option("--pane")?;
    let cwd = args.text_option("--cwd")?;
    if pane.is_some() && cwd.is_some() {
        return Err(CliError::Conflicting("--pane", "--cwd"));
    }
    Ok(ReviewTarget { pane, cwd })
}
