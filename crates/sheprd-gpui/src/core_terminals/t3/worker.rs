//! The blocking side of the T3 Code mirror: finding the server, reading its
//! thread list, pairing, and starting a thread's chat. Each runs on a short
//! worker thread of its own, never on the UI thread.

use secrecy::SecretString;
use sheprd_backend::{Backend as _, RunState, Spawn, TerminalId};
use sheprd_core_client::CoreBackend;
use sheprd_t3::{discover, http::Server, shell::Shell, token};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{Receiver, sync_channel},
};

/// The label a thread's chat terminal carries: `ENVIRONMENT/THREAD`, so a
/// later read finds the chat already started for it.
pub(super) const THREAD_LABEL: &str = "sheprd.t3.thread";

/// What one read of this computer found.
#[derive(Debug)]
pub(super) enum Found {
    /// No T3 Code server answers here.
    NoServer,
    /// A server answers, and Sheprd holds no token it accepts.
    Unpaired { environment: String },
    /// The server's thread list, and the chat terminal started for each
    /// thread, by thread id.
    Listed(Listing),
    /// The read failed for another reason; what was last read stays.
    Failed(String),
}

/// A server's thread list as last read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Listing {
    pub(super) environment: String,
    pub(super) shell: Shell,
    pub(super) opened: HashMap<String, TerminalId>,
}

/// Where Sheprd keeps its T3 Code access token: the file the worktree
/// dialog's T3 chats read too.
pub(super) fn token_file() -> Option<PathBuf> {
    sheprd_client::local_path::home_dir().map(|home| home.join(".sheprd-t3-token"))
}

/// T3 Code's data directory, as a login shell would name it.
fn t3_home() -> Option<PathBuf> {
    let var = sheprd_client::login_env::var("T3CODE_HOME");
    let home = sheprd_client::local_path::home_dir();
    discover::t3_home(var.as_deref(), home.as_deref())
}

/// The server running on this computer, if one answers, with its
/// environment id.
fn server() -> Option<(Server, String)> {
    let origin = discover::local_origin(&t3_home()?).ok()?;
    let server = Server::new(origin);
    let descriptor = server.describe().ok()?;
    Some((server, descriptor.environment_id))
}

/// Reads this computer's T3 Code server, and the chats `core` runs for its
/// threads.
fn read(core: Option<&CoreBackend>, token_file: &Path) -> Found {
    let Some((server, environment)) = server() else {
        return Found::NoServer;
    };
    let Ok(token) = token::load(token_file, &environment) else {
        return Found::Unpaired { environment };
    };
    let shell = match sheprd_t3::shell::read(&server, &token) {
        Ok(shell) => shell,
        // A token the server no longer accepts: revoked, or expired.
        Err(sheprd_t3::Error::Status {
            status: 401 | 403, ..
        }) => return Found::Unpaired { environment },
        Err(error) => return Found::Failed(error.to_string()),
    };
    let opened = core
        .and_then(|core| core.terminals().ok())
        .map(|terminals| opened(&environment, terminals))
        .unwrap_or_default();
    Found::Listed(Listing {
        environment,
        shell,
        opened,
    })
}

/// The running chat terminal of each of `environment`'s threads.
pub(super) fn opened(
    environment: &str,
    terminals: Vec<sheprd_backend::TerminalInfo>,
) -> HashMap<String, TerminalId> {
    (terminals.into_iter())
        .filter(|terminal| terminal.state == RunState::Running)
        .filter_map(|terminal| {
            let label = terminal.labels.get(THREAD_LABEL)?;
            let (server, thread) = label.split_once('/')?;
            (server == environment).then(|| (thread.to_owned(), terminal.id))
        })
        .collect()
}

/// Exchanges a pairing code from the server's own command line for a token
/// kept in `token_file`. Asked for by the user, never on its own.
fn pair(token_file: &Path) -> Result<(), String> {
    let (server, environment) = server().ok_or_else(|| "T3 Code no longer answers".to_owned())?;
    let mut command = Command::new("t3");
    command.args([
        "auth", "pairing", "create", "--label", "Sheprd", "--ttl", "5m", "--json",
    ]);
    // The app may start without the user's PATH, where `t3` lives.
    sheprd_client::login_env::apply(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("could not run t3: {error}"))?;
    if !output.status.success() {
        return Err(format!("t3 auth pairing create failed ({})", output.status));
    }
    #[derive(serde::Deserialize)]
    struct Pairing {
        credential: SecretString,
    }
    let pairing: Pairing = serde_json::from_slice(&output.stdout)
        .map_err(|_| "t3 auth pairing create printed no credential".to_owned())?;
    let access = server
        .sign_in(&pairing.credential, "Sheprd")
        .map_err(|error| error.to_string())?;
    token::save(token_file, &environment, &access.token).map_err(|error| error.to_string())
}

/// Runs `work` on a worker thread named `name`, its answer on the returned
/// channel.
fn spawn<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<Receiver<T>> {
    let (answer, answered) = sync_channel(1);
    let started = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = answer.send(work());
        });
    match started {
        Ok(_) => Some(answered),
        Err(error) => {
            tracing::warn!(%error, "Could not start a T3 Code worker");
            None
        }
    }
}

pub(super) fn send_read(core: Option<CoreBackend>, token_file: PathBuf) -> Option<Receiver<Found>> {
    spawn("sheprd-t3-read", move || read(core.as_ref(), &token_file))
}

pub(super) fn send_pair(token_file: PathBuf) -> Option<Receiver<Result<(), String>>> {
    spawn("sheprd-t3-pair", move || pair(&token_file))
}

/// Starts `spawn` in `core`: a thread's chat.
pub(super) fn send_start(
    core: CoreBackend,
    spawn_: Spawn,
) -> Option<Receiver<Result<TerminalId, String>>> {
    spawn("sheprd-t3-open", move || {
        core.spawn(&spawn_)
            .map(|info| info.id)
            .map_err(|error| error.to_string())
    })
}
