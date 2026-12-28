//! What a chat hears about an automatic Teleport move its agent asked for:
//! where it runs now, or why it stayed.
//!
//! This module owns the words, so what the chat program writes is what
//! [`crate::Automatic`] reads back.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Automatic, excerpt::one_line};

/// Characters of a host's name, and of a reason or a list.
const MAX_HOST: usize = 80;
const MAX_REASON: usize = 400;

/// What the agent is told after the news, on a line of its own.
pub const MOVED_FOOTER: &str = "Build caches and ignored files stayed on the earlier computer, \
as did background commands and everything outside the worktree, so rebuild or look again before \
you rely on any of it. The worktree's folder may have another path here: ask your shell for it. \
Continue your task here.";
/// The same when small ignored files went along.
pub const MOVED_WITH_FILES_FOOTER: &str = "Small ignored files, such as local settings, were \
copied too. Build caches and other ignored files stayed on the earlier computer, as did \
background commands and everything outside the worktree, so rebuild or look again before you rely \
on any of it. The worktree's folder may have another path here: ask your shell for it. Continue \
your task here.";
/// The same for a chat that was not moved.
pub const STAYED_FOOTER: &str = "Everything here runs as before. Continue your task here; asking \
again at once would get the same answer.";

const MOVED: &str = "Moved to ";
const MOVED_FROM: &str = ": this chat and its worktree now run there. Sheprd moved them \
automatically from ";
const STAYED: &str = "Stayed on ";
const STAYED_WHY: &str = ": the automatic move did not happen. ";
const LEFT: &str = "Also left behind: ";

/// How an automatic move ended, for the chat whose agent asked for it. It
/// names no folder: a host chooses those, and an agent would read one as
/// Sheprd's words.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "news")]
pub enum MoveNews {
    /// The chat hearing this is the moved one.
    Moved {
        host: String,
        from: String,
        /// The MCP servers given to this chat alone, which do not move.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left: Vec<String>,
        /// Whether small ignored files went along. Which ones is not said:
        /// their names are not Sheprd's words.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        files: bool,
    },
    /// The chat hearing this is the one that asked, where it was.
    Stayed { host: String, reason: String },
}

/// The words without [`Automatic::header`], one paragraph a line.
impl fmt::Display for MoveNews {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Moved {
                host,
                from,
                left,
                files,
            } => {
                let (host, from) = (one_line(host, MAX_HOST), one_line(from, MAX_HOST));
                write!(f, "{MOVED}{host}{MOVED_FROM}{from}.\n\n")?;
                if !left.is_empty() {
                    let left = one_line(&left.join(", "), MAX_REASON);
                    write!(f, "{LEFT}{left}.\n\n")?;
                }
                f.write_str(if *files {
                    MOVED_WITH_FILES_FOOTER
                } else {
                    MOVED_FOOTER
                })
            }
            Self::Stayed { host, reason } => {
                let (host, reason) = (one_line(host, MAX_HOST), one_line(reason, MAX_REASON));
                write!(f, "{STAYED}{host}{STAYED_WHY}{reason}\n\n{STAYED_FOOTER}")
            }
        }
    }
}

impl MoveNews {
    /// The whole prompt.
    pub fn prompt(&self) -> String {
        format!("{}\n\n{self}", Automatic::Move.header())
    }

    /// The row a client shows for `line`, when it opens this news.
    pub(crate) fn row(line: &str) -> Option<String> {
        if let Some(rest) = line.strip_prefix(MOVED) {
            let (host, from) = rest.split_once(MOVED_FROM)?;
            let from = from.strip_suffix('.')?;
            return Some(format!("Moved to {host} from {from}"));
        }
        let (host, reason) = line.strip_prefix(STAYED)?.split_once(STAYED_WHY)?;
        Some(format!(
            "Stayed on {host}: {}",
            reason.trim_end_matches('.')
        ))
    }

    /// Whether `line` is one of the others this news is made of.
    pub(crate) fn extra(line: &str) -> bool {
        [MOVED_FOOTER, MOVED_WITH_FILES_FOOTER, STAYED_FOOTER].contains(&line)
            || line.starts_with(LEFT)
    }
}
