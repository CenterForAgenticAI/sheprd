//! The lines typed into a shell to start a chat or an agent in its pane.

use super::{Launcher, PROGRAM_ENV};
use sheprd_chat_protocol::{Agent, PI_PROGRAM_ENV};

/// The line typed into a new chat tab, the same as Sheprd types: the
/// program comes from the tab's environment, so nothing typed depends on
/// where it is installed.
pub(super) fn command_line(launcher: &Launcher, agent: Agent) -> String {
    if cfg!(windows) {
        let args = launcher.words(agent, powershell_quote);
        format!("& $env:{PROGRAM_ENV} {args}")
    } else {
        // `sh` reads the words, and the pane's shell the whole script.
        let args = launcher.words(agent, sheprd_client::shell_quote);
        let script = format!("exec \"${PROGRAM_ENV}\" {args}");
        format!(" sh -c {}", sheprd_client::shell_quote(&script))
    }
}

pub(super) fn powershell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "''"))
}

/// The line for a pane made without the program in its environment: the
/// pi choice travels in the line, as the desktop's worktree root pane does.
pub(super) fn direct_command_line(launcher: &Launcher, agent: Agent) -> String {
    let program = launcher.program.to_string_lossy();
    let pi = launcher.pi_program.map(|program| program.name());
    let args = if cfg!(windows) {
        launcher.words(agent, powershell_quote)
    } else {
        launcher.words(agent, sheprd_client::shell_quote)
    };
    command_line_with_pi(&program, pi, &args)
}

/// A terminal line that runs `program` with `args` appended (empty for
/// none), exporting the chat's pi choice as `PI_PROGRAM_ENV=name` first
/// when `pi` names it. The program is quoted for the shell running the
/// line, and the name too under PowerShell.
pub(super) fn command_line_with_pi(program: &str, pi: Option<&str>, args: &str) -> String {
    let args = if args.is_empty() {
        String::new()
    } else {
        format!(" {args}")
    };
    if cfg!(windows) {
        let head = pi
            .map(|name| format!("$env:{PI_PROGRAM_ENV}={}; & ", powershell_quote(name)))
            .unwrap_or_else(|| "& ".to_owned());
        format!("{head}{}{args}", powershell_quote(program))
    } else {
        let head = pi
            .map(|name| format!(" env {PI_PROGRAM_ENV}={name} "))
            .unwrap_or_else(|| " ".to_owned());
        format!("{head}{}{args}", sheprd_client::shell_quote(program))
    }
}
