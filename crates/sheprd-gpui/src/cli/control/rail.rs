//! `chat rail`: list, add, or remove right-sidebar panels. A panel is given
//! as JSON, or built from flags ([`build`]) so a shell script needs none.

mod build;

use super::unknown;
use crate::cli::{CliError, args::Args};
use sheprd_chat_protocol::RailPanel;

/// Whose right sidebar a `chat rail` command is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RailTarget {
    /// The pane the chat runs in, or the chat's endpoint id; else the
    /// caller's own chat.
    pub pane: Option<String>,
    /// Every chat in the worktree, rather than the one chat.
    pub worktree: bool,
    /// A folder in the worktree, which needs no chat to be running.
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatRailCommand {
    List {
        target: RailTarget,
    },
    Upsert {
        panel: PanelSource,
        target: RailTarget,
    },
    Remove {
        id: String,
        target: RailTarget,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelSource {
    /// Panel JSON, `-` for standard input, or `@path` for a file.
    Json(String),
    /// Built from flags, and valid.
    Built(Box<RailPanel>),
}

pub(super) fn rail(args: &mut Args) -> Result<ChatRailCommand, CliError> {
    // Flags first, as they may come before the verb.
    let target = target(args)?;
    let parts = build::Parts::take(args)?;
    let verb = args.verb();
    let command = match verb.as_ref().map(|verb| verb.to_str()) {
        None | Some(Some("list")) => ChatRailCommand::List { target },
        Some(Some("add" | "upsert" | "set")) => {
            let source = args.required_text("a panel id, panel JSON, `-` for stdin, or `@FILE`")?;
            // No JSON, `-`, or `@FILE` reads as an id.
            let panel = if sheprd_chat_protocol::rail::valid_id(&source) && source != "-" {
                PanelSource::Built(Box::new(parts.panel(source)?))
            } else {
                parts.refuse("panel JSON")?;
                PanelSource::Json(source)
            };
            return Ok(ChatRailCommand::Upsert { panel, target });
        }
        Some(Some("remove" | "rm" | "delete")) => {
            let id = args.required_text("a panel id")?;
            if !sheprd_chat_protocol::rail::valid_id(&id) {
                return Err(CliError::InvalidValue("ID"));
            }
            ChatRailCommand::Remove { id, target }
        }
        Some(_) => return Err(unknown("chat rail", verb.unwrap_or_default())),
    };
    parts.refuse("chat rail list or remove")?;
    Ok(command)
}

fn target(args: &mut Args) -> Result<RailTarget, CliError> {
    let pane = args.text_option("--pane")?;
    let cwd = args.text_option("--cwd")?;
    if pane.is_some() && cwd.is_some() {
        return Err(CliError::Conflicting("--pane", "--cwd"));
    }
    Ok(RailTarget {
        worktree: args.flag("--worktree") || cwd.is_some(),
        pane,
        cwd,
    })
}
