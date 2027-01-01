//! Putting one item on one host, blocking on a background worker: the
//! pinned herdr-core, `sheprd-acp`, an agent, or a clone of a repository.
//! Each step leaves what is already there alone.

use super::{
    plan::{Item, Method, Repo},
    recipe, survey,
};
use crate::{
    cloud_setup::Agent,
    i18n::{Localize, fl},
    teleport::Host,
};
use sheprd_client::{ConnectTarget, ScriptLimits, shell_quote};
use std::{sync::atomic::AtomicBool, time::Duration};

/// An installer can download for minutes without printing anything.
const INSTALL_IDLE: Duration = Duration::from_secs(10 * 60);
const INSTALL_OUTPUT: u64 = 256 * 1024;
/// A survey answers within this, or the host is taken as unreachable.
const SURVEY_IDLE: Duration = Duration::from_secs(60);

/// Why a step did not finish.
#[derive(Debug)]
pub(crate) enum Failed {
    Suite(crate::host_setup::suite::Error),
    Core(crate::core_terminals::install::Failed),
    Chats(crate::remote::links::Error),
    Script(sheprd_client::Error),
    /// The host's survey said this cannot be done there.
    Blocked(crate::host_setup::plan::Need),
    Unsupported,
}

impl Localize for Failed {
    fn localize(&self) -> String {
        match self {
            Self::Suite(error) => crate::notifications::safe_text(&error.to_string(), 300),
            Self::Core(error) => error.localize(),
            // Its messages are English only, as pairing shows them.
            Self::Chats(error) => error.to_string(),
            Self::Script(error) => error.localize(),
            Self::Blocked(need) => crate::host_setup::view::need_text(*need),
            Self::Unsupported => fl!("host-setup-unsupported"),
        }
    }
}

/// Runs the survey script on `host`.
pub(crate) fn survey(
    host: &Host,
    repos: Option<&[Repo]>,
    cancelled: &AtomicBool,
) -> Result<survey::Survey, sheprd_client::Error> {
    let script = repos.map_or_else(survey::base_script, survey::script);
    let report = host.capture_within(&script, SURVEY_IDLE, cancelled)?;
    let report = &report[..report.len().min(survey::MAX_REPORT)];
    Ok(survey::parse(&String::from_utf8_lossy(report)))
}

/// Puts `item` on the host with `method`.
pub(crate) fn install(
    target: &ConnectTarget,
    host: &Host,
    item: Item,
    method: Method,
    repos: &[Repo],
    cancelled: &AtomicBool,
    progress: &crate::host_setup::suite::Reporter,
) -> Result<(), Failed> {
    match (item, method) {
        (Item::Suite, _) => {
            crate::host_setup::suite::install(host, cancelled, progress).map_err(Failed::Suite)
        }
        (Item::Core, _) => crate::core_terminals::install::install_until(target, cancelled)
            .map(drop)
            .map_err(Failed::Core),
        (Item::Chats, _) => {
            crate::remote::links::install::ensure_chats(host, cancelled).map_err(Failed::Chats)
        }
        (Item::Agent(agent), method) => {
            let script = recipe::install_script(agent, method).ok_or(Failed::Unsupported)?;
            run(host, &script, cancelled)
        }
        (Item::Repo(index), _) => {
            let repo = repos.get(index).ok_or(Failed::Unsupported)?;
            run(host, &clone_script(repo), cancelled)
        }
    }
}

/// Whether `agent` is signed in on `host` now.
pub(crate) fn signed_in(
    host: &Host,
    agent: Agent,
    cancelled: &AtomicBool,
) -> Result<bool, sheprd_client::Error> {
    let script = format!(
        // i18n: data
        "if {}; then echo yes; fi\n",
        recipe::signed_in_test(agent)
    );
    let answer = host.capture_within(&script, SURVEY_IDLE, cancelled)?;
    Ok(String::from_utf8_lossy(&answer).trim() == "yes")
}

fn run(host: &Host, script: &str, cancelled: &AtomicBool) -> Result<(), Failed> {
    host.stream(
        script,
        &[][..],
        std::io::sink(),
        ScriptLimits {
            output: INSTALL_OUTPUT,
            idle: INSTALL_IDLE,
        },
        cancelled,
    )
    .map(drop)
    .map_err(Failed::Script)
}

/// Clones `repo` into its folder under the host's home. Git never asks
/// for a password: a host without access to the remote fails, and says so.
pub(crate) fn clone_script(repo: &Repo) -> String {
    format!(
        // i18n: data
        r#"dir="$HOME"/{path}
if [ -e "$dir" ]; then echo "$dir already exists" >&2; exit 3; fi
mkdir -p "$(dirname "$dir")"
GIT_TERMINAL_PROMPT=0
: "${{GIT_SSH_COMMAND:=ssh -o BatchMode=yes}}"
export GIT_TERMINAL_PROMPT GIT_SSH_COMMAND
git clone -- {url} "$dir"
"#,
        path = shell_quote(&repo.path),
        url = shell_quote(&repo.url),
    )
}

/// The program of a sign-in tab: the agent's sign-in from the host's home,
/// with the `PATH` its install used, then the user's shell left open.
pub(crate) fn sign_in_argv(agent: Agent) -> Vec<String> {
    let line = format!(
        // i18n: data
        r#"cd; PATH="$HOME/.local/bin:$HOME/.local/share/mise/shims:$HOME/.bun/bin:$HOME/.npm-global/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"; export PATH; {}; exec "${{SHELL:-/bin/sh}}" -l"#,
        recipe::sign_in_command(agent)
    );
    ["/bin/sh".to_owned(), "-c".to_owned(), line].to_vec()
}
