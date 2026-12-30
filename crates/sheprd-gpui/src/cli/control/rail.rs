//! `chat rail`: list, add, or remove right-sidebar panels. A panel is given
//! as JSON, or built from flags ([`build`]) so a shell script needs none.

mod build;

use super::unknown;
use crate::cli::{CliError, args::Args};
use sheprd_chat_protocol::{RailPanel, prs_ready};
use std::ffi::OsString;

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
    /// Show the Get PRs ready panel, or end it, in the one chat of `pane` or else
    /// the caller's own.
    PrsReady {
        state: prs_ready::State,
        /// Pull requests besides those the agent worked on, when turned on.
        urls: Vec<String>,
        pane: Option<String>,
    },
    /// Run a command, showing how it goes in a panel.
    Run(ChatRailRun),
}

/// `chat rail run [--name NAME] [--id ID] [--title TITLE] [--worktree] -- COMMAND...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRailRun {
    /// The check's row in the panel; the command itself when left out.
    pub name: Option<String>,
    /// The panel, which every run naming the same one shares.
    pub id: String,
    pub title: String,
    pub worktree: bool,
    /// The program and its arguments, exactly as given.
    pub command: Vec<OsString>,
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
    let mut parts = build::Parts::take(args)?;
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
        Some(Some("prs-ready")) => {
            if target.worktree {
                let flag = if target.cwd.is_some() {
                    "--cwd"
                } else {
                    "--worktree"
                };
                return Err(CliError::Conflicting("prs-ready", flag));
            }
            parts.refuse("chat rail prs-ready")?;
            let mut urls = Vec::new();
            while let Some(word) = args.optional_text()? {
                urls.push(word);
            }
            let state = match urls.first().map(String::as_str) {
                Some("on") => prs_ready::State::On,
                Some("done") => prs_ready::State::Done,
                Some("stop") => prs_ready::State::Stopped,
                _ => {
                    urls.insert(0, String::new());
                    prs_ready::State::On
                }
            };
            urls.remove(0);
            if state != prs_ready::State::On && !urls.is_empty() {
                return Err(CliError::InvalidValue("chat rail prs-ready"));
            }
            return Ok(ChatRailCommand::PrsReady {
                state,
                urls,
                pane: target.pane,
            });
        }
        Some(Some("run")) => {
            // `--cwd` and `--pane` name another chat's panels, but the
            // command runs here: refused rather than taken for where to run.
            if target.cwd.is_some() {
                return Err(CliError::Conflicting("run", "--cwd"));
            }
            if target.pane.is_some() {
                return Err(CliError::Conflicting("run", "--pane"));
            }
            let title = parts.take_title();
            parts.refuse("chat rail run")?;
            let command = args.trailing().unwrap_or_default();
            if command.first().is_none_or(|program| program.is_empty()) {
                return Err(CliError::MissingArgument {
                    command: "chat rail run",
                    what: "-- COMMAND",
                });
            }
            let id = args.text_option("--id")?.unwrap_or_else(|| "tests".into());
            if !sheprd_chat_protocol::rail::valid_id(&id) {
                return Err(CliError::InvalidValue("--id"));
            }
            return Ok(ChatRailCommand::Run(ChatRailRun {
                name: args.text_option("--name")?,
                id,
                title: title.unwrap_or_else(|| "Tests".into()),
                worktree: target.worktree,
                command,
            }));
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
