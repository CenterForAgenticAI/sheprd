//! Moving a CLI agent in a tmux pane into a chat on this host: same pane,
//! same conversation, as `sheprd_core_client::convert` does in a herdr-core
//! terminal. tmux reports neither an agent's status nor its session, so the
//! evidence is read beside the pane, on the host that runs it:
//!
//! - the job in front of the pane's terminal (its foreground process group),
//!   which must be the agent itself, started by the pane's own shell, and
//!   keep the same PID and birth throughout;
//! - the record Claude Code keeps of that very process
//!   (`~/.claude/sessions/<pid>.json`), checked against its birth stamp,
//!   which names its session and says whether it is between turns.
//!
//! Only Claude Code keeps such a record. Other agents report no turn status
//! in a tmux pane, so stopping one could cut a turn short: they are refused
//! before anything is touched, as is any doubt. Nothing guesses the newest
//! session. Like herdr-core, tmux has no compare-and-act fence on its key
//! and text delivery: the evidence is read again before every interrupt and
//! before the line is typed, which narrows but cannot close that window.

use crate::{Error, Result, Tmux};
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::{Agent, EndpointId, restore};
use sheprd_client::herdr::{
    AgentKind,
    convert::{self, Resume},
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// A process on the pane's host, as conversion reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Process {
    pub(crate) pid: u32,
    pub(crate) parent: u32,
    /// Its birth on its host, telling it apart from a later process that
    /// reuses the PID.
    pub(crate) started: u64,
    pub(crate) name: String,
    pub(crate) argv: Vec<String>,
    pub(crate) cwd: Option<PathBuf>,
}

/// What conversion reads of, and does to, one tmux pane.
pub(crate) trait Pane {
    /// The PID of the program tmux started in the pane, its shell; an
    /// error once the pane is gone or its program exited.
    fn shell(&self) -> Result<u32>;
    /// The process group in front of the pane's terminal.
    fn front_group(&self, shell: u32) -> Option<u32>;
    fn process(&self, pid: u32) -> Option<Process>;
    /// What Claude Code records of its process `pid`.
    fn claude(&self, pid: u32) -> Result<sheprd_core_client::sessions::ClaudeSession>;
    fn interrupt(&self) -> Result<()>;
    /// Types `line` into the shell and presses Enter.
    fn type_line(&self, line: &str) -> Result<()>;
    fn wait(&self);
}

/// The agent in front of the pane's shell.
#[derive(Debug, PartialEq, Eq)]
struct Front {
    shell: u32,
    agent: Process,
}

/// Whether `process` is `agent` itself, not a shell or another program.
fn runs(process: &Process, agent: Agent) -> bool {
    AgentKind::identify(None, &process.name, &process.argv)
        .is_some_and(|kind| kind.name() == agent.name())
}

/// The agent in front of the pane, started by its shell; refused when the
/// shell is in front, another program is, or the agent is the pane's own
/// program, which leaves no shell to start the chat in.
fn front(pane: &impl Pane, agent: Agent) -> Result<Front> {
    let shell = pane.shell()?;
    let group = pane.front_group(shell).ok_or(convert::Error::Moved)?;
    if group == shell {
        let own = pane.process(shell).ok_or(convert::Error::Moved)?;
        return Err(if runs(&own, agent) {
            convert::Error::NoShell(agent)
        } else {
            convert::Error::NotRunning(agent)
        }
        .into());
    }
    let process = pane.process(group).ok_or(convert::Error::Moved)?;
    if process.parent != shell || !runs(&process, agent) {
        return Err(convert::Error::NotRunning(agent).into());
    }
    Ok(Front {
        shell,
        agent: process,
    })
}

/// Whether the pane's own shell has its terminal back.
fn shell_back(pane: &impl Pane, shell: u32) -> Result<bool> {
    let now = pane.shell()?;
    if now != shell {
        return Err(convert::Error::Moved.into());
    }
    Ok(pane.front_group(shell) == Some(shell))
}

/// The session the agent's own record names, once it says the agent is
/// between turns.
fn idle_session(pane: &impl Pane, agent: Agent, pid: u32) -> Result<String> {
    let record = match pane.claude(pid) {
        Ok(record) => record,
        Err(Error::Evidence(error)) if absent(&error) => {
            return Err(convert::Error::NoCoreSession(agent).into());
        }
        Err(error) => return Err(error),
    };
    if !restore::session_id_is_plain(&record.session) {
        return Err(convert::Error::NoCoreSession(agent).into());
    }
    if !record.idle {
        return Err(convert::Error::Busy(agent).into());
    }
    Ok(record.session)
}

/// Whether the agent's record is missing, rather than unreadable.
fn absent(error: &sheprd_core_client::Error) -> bool {
    matches!(error, sheprd_core_client::Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound)
        || matches!(
            error,
            sheprd_core_client::Error::Sessions(sheprd_core_client::sessions::Error::Absent)
        )
}

/// Blocking: moves `agent` in `pane` into a chat run by `program`, a path on
/// the pane's host. Every refusal before the agent stops leaves it running;
/// `cancelled` ends the move between rounds. Returns the chat's endpoint,
/// which the chat publishes in the pane's tmux session once it starts.
pub(crate) fn run_with(
    pane: &impl Pane,
    agent: Agent,
    program: &Path,
    cancelled: &AtomicBool,
) -> Result<EndpointId> {
    if !convert::convertible(agent) {
        return Err(convert::Error::Unsupported(agent).into());
    }
    // Only Claude Code records whether it is between turns.
    if agent != Agent::Claude {
        return Err(convert::Error::Unsupported(agent).into());
    }
    let before = front(pane, agent)?;
    let session = idle_session(pane, agent, before.agent.pid)?;
    let resume = Resume {
        agent,
        cwd: before
            .agent
            .cwd
            .as_deref()
            .and_then(Path::to_str)
            .filter(|cwd| !cwd.is_empty())
            .ok_or(convert::Error::NotRunning(agent))?
            .to_owned(),
        flags: sheprd_core_client::convert::chat_flags(AgentKind::Claude, &before.agent.argv)?,
        session: session.clone(),
    };
    resume.folder_here()?;
    let endpoint = EndpointId::random();
    let line = sheprd_core_client::convert::chat_line(&resume, program, &endpoint)?;
    convert::stop(
        agent,
        || shell_back(pane, before.shell),
        || {
            // The same process, still idle on the same session, before
            // every key: never interrupt a turn or another program.
            if front(pane, agent)? != before
                || idle_session(pane, agent, before.agent.pid)? != session
            {
                return Err(convert::Error::Moved.into());
            }
            pane.interrupt()
        },
        || pane.wait(),
        cancelled,
    )?;
    // Stopped once the agent left: its session is left to continue by
    // hand, and no chat starts.
    if cancelled.load(Ordering::Acquire) {
        return Err(convert::Error::Stopped.into());
    }
    if !shell_back(pane, before.shell)? {
        return Err(convert::Error::Moved.into());
    }
    pane.type_line(&line)?;
    Ok(endpoint)
}

/// A pane of the tmux server on this host.
struct Local<'a> {
    tmux: &'a Tmux,
    id: &'a TerminalId,
    home: &'a Path,
}

impl Pane for Local<'_> {
    fn shell(&self) -> Result<u32> {
        let mut cmd = self.tmux.command();
        cmd.args([
            "display-message",
            "-p",
            "-t",
            &format!("{}:", Tmux::target(self.id)?),
            "#{pane_dead}|#{pane_pid}",
        ]);
        let out = self.tmux.run(cmd)?;
        let text = String::from_utf8_lossy(&out);
        match text.trim().split_once('|') {
            Some(("0", pid)) => pid
                .parse()
                .ok()
                .filter(|pid| *pid > 0)
                .ok_or(Error::Invalid),
            _ => Err(convert::Error::Moved.into()),
        }
    }

    fn front_group(&self, shell: u32) -> Option<u32> {
        sheprd_client::herdr::processes::local_foreground_group(shell)
    }

    fn process(&self, pid: u32) -> Option<Process> {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        let before = sheprd_client::herdr::processes::local_identity(pid)?;
        let mut system = System::new();
        let id = Pid::from_u32(pid);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[id]),
            false,
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::Always)
                .with_cwd(UpdateKind::Always),
        );
        let found = system.process(id)?;
        let process = Process {
            pid,
            parent: before.parent,
            started: before.started,
            name: found.name().to_str()?.to_owned(),
            argv: found
                .cmd()
                .iter()
                .map(|arg| arg.to_str().map(str::to_owned))
                .collect::<Option<_>>()?,
            cwd: found.cwd().map(Path::to_path_buf),
        };
        // Read about one process: a PID reused meanwhile is no answer.
        (sheprd_client::herdr::processes::local_identity(pid)? == before).then_some(process)
    }

    fn claude(&self, pid: u32) -> Result<sheprd_core_client::sessions::ClaudeSession> {
        sheprd_core_client::sessions::claude_session(pid, self.home)
            .map_err(|error| Error::Evidence(Box::new(error)))
    }

    fn interrupt(&self) -> Result<()> {
        self.tmux.send_keys(self.id, &["C-c".to_owned()])
    }

    fn type_line(&self, line: &str) -> Result<()> {
        self.tmux.type_line(self.id, line)
    }

    fn wait(&self) {
        std::thread::sleep(convert::POLL);
    }
}

impl Tmux {
    /// Blocking, on the host whose tmux server runs `id`: moves `agent` in
    /// that pane into a chat run by `program`, a path on this host; `home`
    /// holds the agent's own records. A server on another host is refused:
    /// its processes and records are read there, by its own `sheprd-acp`.
    pub fn convert(
        &self,
        id: &TerminalId,
        agent: Agent,
        program: &Path,
        home: &Path,
        cancelled: &AtomicBool,
    ) -> Result<EndpointId> {
        if self.target.is_some() || cfg!(windows) || !id.is_tmux() {
            return Err(convert::Error::Moved.into());
        }
        run_with(
            &Local {
                tmux: self,
                id,
                home,
            },
            agent,
            program,
            cancelled,
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
