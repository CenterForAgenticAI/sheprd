//! Stateless builders for the shell lines and `tab.create` payloads that start
//! a `herdr-acp` chat inside a Herdr 1 tab.

use super::{AgentChoice, PROGRAM, PROGRAM_ENV, launch_env, profile_assignment};
use serde_json::json;
use sheprd_chat_protocol::{Agent, PiProgram};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// The program beside this app's executable, as the bundle and `cargo
/// build` lay it out, else the first on the login shell's `PATH`. Blocking:
/// run it off the UI thread.
pub(crate) fn locate() -> Option<PathBuf> {
    crate::bundled::locate(PROGRAM)
}

#[cfg(test)]
pub(crate) fn locate_in(exe: Option<&Path>, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    crate::bundled::locate_in(PROGRAM, exe, path)
}

/// The line typed into the new tab's shell. On Unix `sh` runs it, so it
/// reads the same from bash, zsh, fish, or nushell; on Windows it is the
/// PowerShell Herdr gives panes. A leading space keeps it out of the history
/// of shells that honor that. The shell stays when the chat quits, so an
/// agent that failed to start leaves its message on screen.
/// With `brief`, the line reads its file from the tab's environment; with
/// `resume`, it continues that session.
pub(crate) fn command_line(
    agent: Agent,
    choice: AgentChoice,
    brief: Option<&crate::chat::brief::Brief>,
    resume: Option<&crate::chat::resume::Resume>,
) -> String {
    let mut options = choice
        .option()
        .map_or_else(String::new, |option| format!("{option} "));
    if let Some(brief) = brief {
        options.push_str(&brief.line_words());
    }
    if let Some(resume) = resume {
        options.push_str(&resume.line_words());
    }
    if cfg!(windows) {
        format!("& $env:{PROGRAM_ENV} {options}{agent}")
    } else {
        let profile = profile_assignment(agent);
        format!(" sh -c '{profile}exec \"${PROGRAM_ENV}\" {options}{agent}'")
    }
}

/// [`command_line`] for a shell Herdr opened without the program in its
/// environment, such as a new worktree's root pane: its path and the
/// `[chat.env]` variables ride in the line. Read by `sh`, so not for
/// Windows panes; `None` when a word holds a quote or control character.
/// A `brief` the chat starts with is named before the agent.
pub(crate) fn shell_line(
    agent: Agent,
    program: &Path,
    choice: AgentChoice,
    env: &BTreeMap<String, String>,
    brief: Option<&crate::chat::brief::Brief>,
) -> Option<String> {
    let mut words = shell_words(agent, program, choice, env)?;
    if let Some(brief) = brief {
        brief.insert_into(&mut words);
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    sheprd_client::quoted_line(&words)
}

/// The words [`shell_line`] quotes: any `env` assignments, the program,
/// its choice option, and the agent's name last, where options such as a
/// brief go before it. `None` when the program's path is not UTF-8.
pub(crate) fn shell_words(
    agent: Agent,
    program: &Path,
    choice: AgentChoice,
    env: &BTreeMap<String, String>,
) -> Option<Vec<String>> {
    let mut words = Vec::with_capacity(env.len() + 4);
    if agent == Agent::Moltis || !env.is_empty() {
        words.push("env".to_owned());
        words.extend(launch_env(agent, env).map(|(name, value)| format!("{name}={value}")));
    }
    words.push(program.to_str()?.to_owned());
    words.extend(choice.option().map(str::to_owned));
    words.push(agent.name().to_owned());
    Some(words)
}

/// The line typed into a new tab on an SSH host: the first `sheprd-acp`
/// found there, managed builds first, else a message saying where
/// to install it, which stays on screen.
/// With `brief`, the program there reads the copy its tab's environment names.
/// `pi_program` rides along as an `env` assignment, the way a local line
/// carries the app's chat environment, so the host starts the chosen
/// pi-family program instead of the first it finds.
pub(crate) fn remote_command_line(
    agent: Agent,
    brief: Option<&crate::chat::brief::Brief>,
    pi_program: PiProgram,
) -> String {
    let args = format!(
        "{}{agent}",
        brief.map_or_else(String::new, crate::chat::brief::Brief::remote_words)
    );
    let profile = profile_assignment(agent);
    format!(
        " env {profile}{}={} sh -c {}",
        sheprd_chat_protocol::PI_PROGRAM_ENV,
        pi_program.name(),
        sheprd_client::shell_quote(&crate::chat::remote_program_script(&args))
    )
}

/// `line`, a [`remote_command_line`] whose words read the brief's file from
/// [`crate::chat::brief::FILE_ENV`], with that variable set to the host's copy:
/// a line typed into a pane has no environment of its own to carry it.
pub(crate) fn with_brief_file(line: &str, brief: &crate::chat::brief::Brief) -> String {
    let file = format!(
        " env {}={} ",
        crate::chat::brief::FILE_ENV,
        sheprd_client::shell_quote(&brief.program_file())
    );
    line.replacen(" env ", &file, 1)
}

/// The `tab.create` a chat runs in, labelled after its agent, with the
/// `[chat.env]` variables in its environment. A local chat also carries
/// this app's program there; a remote one finds its host's own.
pub(crate) fn tab_params(
    workspace: &str,
    cwd: Option<&str>,
    agent: Agent,
    program: Option<&Path>,
    extra: &BTreeMap<String, String>,
    focus: bool,
) -> serde_json::Value {
    let mut params = json!({
        "workspace_id": workspace,
        "label": agent.display_name(),
        "focus": focus,
    });
    let mut env: serde_json::Map<String, serde_json::Value> = launch_env(agent, extra)
        .map(|(name, value)| (name.to_owned(), json!(value)))
        .collect();
    if let Some(program) = program {
        env.insert(PROGRAM_ENV.to_owned(), json!(program.to_string_lossy()));
    }
    if !env.is_empty() {
        params["env"] = serde_json::Value::Object(env);
    }
    if let Some(cwd) = cwd {
        params["cwd"] = json!(cwd);
    }
    params
}
