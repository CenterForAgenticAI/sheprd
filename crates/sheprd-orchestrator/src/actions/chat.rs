//! A dispatch that opens a chat rather than an agent's own command line:
//! `sheprd-acp`, typed into the new worktree's Herdr 1 pane as the
//! new-worktree dialog starts one, with the prompt as the chat's brief.
//!
//! The brief rides in a private file `sheprd-acp` reads and then deletes,
//! named by `--brief-file`, so the prompt never sits in the typed line or
//! the shell's history. The file is on this machine, so only a dispatch
//! here can take one.

use super::{Error, Host, Result, herdr};
use std::{io::Write as _, path::Path, sync::atomic::AtomicBool};

/// The option that names the brief's file to `sheprd-acp`.
const BRIEF_OPTION: &str = "--brief-file";

/// How to start the chat: the words that run `sheprd-acp` for the agent,
/// any `env` assignments and the program first and the agent's name last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    pub argv: Vec<String>,
}

impl Chat {
    /// The line typed into the pane: [`Self::argv`] with the brief's option
    /// before the agent's name; `None` when a word cannot be quoted.
    fn line(&self, brief: &Path) -> Option<String> {
        let brief = brief.to_str()?;
        let (agent, program) = self.argv.split_last()?;
        let mut words: Vec<&str> = program.iter().map(String::as_str).collect();
        words.extend([BRIEF_OPTION, brief, agent.as_str()]);
        sheprd_client::quoted_line(&words)
    }
}

/// Starts `chat` in `pane` on `host`, which must be this machine, with
/// `prompt` as its brief. A brief no chat was started for is removed.
pub(super) fn start(
    host: &Host,
    pane: &str,
    chat: &Chat,
    prompt: &str,
    cancelled: &AtomicBool,
) -> Result<()> {
    if !host.is_local() {
        return Err(Error::ChatElsewhere);
    }
    let brief = write_brief(prompt)?;
    let started = chat
        .line(&brief)
        .ok_or(Error::ChatLine)
        .and_then(|line| herdr(host, &["pane", "run", pane, &line], STARTING, cancelled));
    if started.is_err() {
        // `sheprd-acp` deletes the file once read; a line Herdr refused
        // started nothing to read it.
        if let Err(error) = std::fs::remove_file(&brief) {
            tracing::warn!(category = "orchestrator", %error, "A chat brief no chat read stays in the temporary folder");
        }
    }
    started.map(drop)
}

const STARTING: &str = "Starting the chat";

/// Writes `prompt` to a new private file; its path.
fn write_brief(prompt: &str) -> Result<std::path::PathBuf> {
    let mut file = tempfile::Builder::new()
        .prefix("sheprd-brief-")
        .suffix(".md")
        .tempfile()
        .map_err(Error::ChatBrief)?;
    file.write_all(prompt.as_bytes())
        .and_then(|()| file.as_file().sync_all())
        .map_err(Error::ChatBrief)?;
    let (_, path) = file.keep().map_err(|error| Error::ChatBrief(error.error))?;
    Ok(path)
}

#[cfg(test)]
mod tests;
