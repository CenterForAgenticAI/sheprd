//! `chat rail`: panels in one chat's right sidebar, or in every chat of a
//! worktree. A worktree reached by its folder needs no chat or app running.
use super::Output;
use crate::{
    chat::{
        pull_requests::{Error, Result},
        rail_cli, rail_target,
    },
    cli::control::{ChatRailCommand, PanelSource, RailTarget},
};
use sheprd_chat_protocol::{RailError, RailPanel, prs_ready::State, rail::MAX_PANEL_BYTES};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

/// Where a command's panels are kept.
enum Place {
    /// One chat's own.
    Chat(PathBuf),
    /// A worktree's, through a chat in it.
    WorktreeChat(PathBuf),
    /// A worktree's, by a folder in it.
    WorktreeDir(PathBuf),
}

impl Place {
    fn of(target: RailTarget) -> Result<Self> {
        let RailTarget {
            pane,
            worktree,
            cwd,
        } = target;
        if let Some(cwd) = cwd {
            return Ok(Self::WorktreeDir(cwd.into()));
        }
        if !worktree {
            return match rail_target::resolve(pane.as_deref()) {
                Ok(chat) => Ok(Self::Chat(chat)),
                Err(Error::NoChat) => Err(Error::NoRailTarget),
                Err(error) => Err(error),
            };
        }
        match rail_target::resolve(pane.as_deref()) {
            Ok(chat) => Ok(Self::WorktreeChat(chat)),
            // Outside a chat, the caller's own folder.
            Err(_) if pane.is_none() => Ok(Self::WorktreeDir(std::env::current_dir()?)),
            Err(error) => Err(error),
        }
    }
}

pub(super) fn rail(command: ChatRailCommand, json: bool) -> crate::Result<Output> {
    match command {
        ChatRailCommand::Run(run) => super::chat::chat_rail_run(&run, json),
        ChatRailCommand::PrsReady { state, urls, pane } => prs_ready(state, urls, pane),
        ChatRailCommand::List { target } => list(&Place::of(target)?),
        ChatRailCommand::Upsert { panel, target } => {
            // Read before the chat is looked for, so bad JSON says so.
            let panel = match panel {
                PanelSource::Built(panel) => *panel,
                PanelSource::Json(source) => parse(&read(source)?)?,
            };
            upsert(&Place::of(target)?, panel)
        }
        ChatRailCommand::Remove { id, target } => remove(&Place::of(target)?, &id),
    }
}

fn prs_ready(state: State, urls: Vec<String>, pane: Option<String>) -> crate::Result<Output> {
    let place = Place::of(RailTarget {
        pane,
        ..RailTarget::default()
    })?;
    let (Place::Chat(chat) | Place::WorktreeChat(chat) | Place::WorktreeDir(chat)) = place;
    rail_cli::set_prs_ready(&chat, state, urls)?;
    let text = match state {
        State::On => {
            "The Get PRs ready panel shows in the chat's right sidebar and follows its pull requests on its \
             own. Run `sheprd chat rail prs-ready done` when they are ready, or `stop` to end it."
        }
        State::Done => "Marked done; the pull requests are no longer watched",
        State::Stopped => "Stopped; the pull requests are no longer watched",
    };
    Output::data(text, &serde_json::json!({ "prs_ready": state }))
}

fn list(place: &Place) -> crate::Result<Output> {
    let line = |panel: &RailPanel| format!("{}  {}", panel.id, panel.title);
    let (lines, json, none): (Vec<String>, _, _) = match place {
        Place::Chat(chat) => {
            let panels = rail_cli::list(chat)?;
            (
                panels.iter().map(line).collect(),
                serde_json::json!({ "panels": panels }),
                "No agent rail panels in this chat",
            )
        }
        Place::WorktreeChat(path) | Place::WorktreeDir(path) => {
            let panels = if matches!(place, Place::WorktreeChat(_)) {
                rail_cli::list_worktree_over_chat(path)?
            } else {
                rail_cli::list_worktree_dir(path)?
            };
            (
                panels.iter().map(|entry| line(&entry.panel)).collect(),
                serde_json::json!({ "scope": "worktree", "panels": panels }),
                "No worktree rail panels for this checkout",
            )
        }
    };
    if lines.is_empty() {
        return Ok(Output::data(none, &json)?.nothing());
    }
    Output::data(lines.join("\n"), &json)
}

fn upsert(place: &Place, panel: RailPanel) -> crate::Result<Output> {
    let entry = match place {
        Place::Chat(chat) => {
            let panel = rail_cli::upsert(chat, panel)?;
            return Output::data(
                format!("{} shows in the chat's right sidebar", panel.title),
                &serde_json::json!({ "upserted": true, "panel": panel }),
            );
        }
        Place::WorktreeChat(chat) => rail_cli::upsert_worktree_over_chat(chat, panel)?,
        Place::WorktreeDir(dir) => rail_cli::upsert_worktree_dir(folder(dir)?, panel)?,
    };
    Output::data(
        format!(
            "{} shows in the worktree's right sidebar",
            entry.panel.title
        ),
        &serde_json::json!({ "upserted": true, "scope": "worktree", "panel": entry }),
    )
}

fn remove(place: &Place, id: &str) -> crate::Result<Output> {
    match place {
        Place::Chat(chat) => {
            rail_cli::remove(chat, id)?;
            return Output::data(
                format!("Removed rail panel `{id}`"),
                &serde_json::json!({ "removed": true, "id": id }),
            );
        }
        Place::WorktreeChat(chat) => rail_cli::remove_worktree_over_chat(chat, id)?,
        Place::WorktreeDir(dir) => rail_cli::remove_worktree_dir(dir, id)?,
    }
    Output::data(
        format!("Removed worktree rail panel `{id}`"),
        &serde_json::json!({ "removed": true, "scope": "worktree", "id": id }),
    )
}

/// `dir`, which must exist: a panel kept for a mistyped path shows nowhere.
fn folder(dir: &Path) -> Result<&Path> {
    let open = |source| Error::Open {
        path: dir.display().to_string(),
        source,
    };
    if std::fs::metadata(dir).map_err(open)?.is_dir() {
        Ok(dir)
    } else {
        Err(open(std::io::ErrorKind::NotADirectory.into()))
    }
}

/// The JSON `source` names, read no further than a panel may be long.
fn read(source: String) -> Result<Vec<u8>> {
    let bounded = |path: &str, reader: std::io::Result<Box<dyn Read>>| {
        let mut bytes = Vec::new();
        reader
            .and_then(|reader| {
                reader
                    .take(MAX_PANEL_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|source| Error::Open {
                path: path.to_owned(),
                source,
            })?;
        Ok(bytes)
    };
    if source == "-" {
        bounded("-", Ok(Box::new(std::io::stdin())))
    } else if let Some(path) = source.strip_prefix('@') {
        bounded(
            path,
            std::fs::File::open(path).map(|file| Box::new(file) as Box<dyn Read>),
        )
    } else {
        Ok(source.into_bytes())
    }
}

fn parse(json: &[u8]) -> Result<RailPanel> {
    if json.len() > MAX_PANEL_BYTES {
        return Err(Error::Panel(RailError::TooLarge));
    }
    let panel: RailPanel = serde_json::from_slice(json).map_err(Error::PanelJson)?;
    panel.validate()?;
    Ok(panel)
}

#[cfg(test)]
mod tests;
