//! A chat publishes its own status to the owning tmux session, so a closed
//! or detached view does not interrupt status updates.
use super::{Error, Result, Tmux, URL_SAFE_NO_PAD};
use base64::Engine as _;
use sheprd_backend::{AgentStatus, TerminalId};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentReport {
    pub pid: u32,
    pub status: AgentStatus,
    pub display: String,
    pub title: Option<String>,
    pub endpoint: Option<String>,
}

impl AgentReport {
    /// Whether this report was written from in-band OSC 7501 status updates
    /// rather than by `sheprd-acp` (which always records its own PID > 0
    /// and/or attach endpoint).
    pub const fn is_osc_report(&self) -> bool {
        self.pid == 0 && self.endpoint.is_none()
    }
}

impl Tmux {
    /// The app's terminal this process was started in.
    pub fn caller() -> Option<TerminalId> {
        Self::caller_in(|key| std::env::var(key).ok())
    }

    pub fn caller_in(var: impl Fn(&str) -> Option<String>) -> Option<TerminalId> {
        if ["HC_TERMINAL_ID", "HERDR_PANE_ID"]
            .iter()
            .any(|key| var(key).is_some_and(|id| !id.is_empty()))
        {
            return None;
        }
        TerminalId::new(var("SHEPRD_TERMINAL_ID")?)
            .ok()
            .filter(TerminalId::is_tmux)
    }

    pub fn report(&self, id: &TerminalId, report: Option<&AgentReport>) -> Result<()> {
        let mut cmd = self.command();
        cmd.args(["set-environment", "-t", &Self::target(id)?]);
        if let Some(report) = report {
            let bytes = serde_json::to_vec(report).map_err(|_| Error::Invalid)?;
            if bytes.len() > 8192 {
                return Err(Error::Invalid);
            }
            cmd.args(["SHEPRD_TMUX_REPORT", &URL_SAFE_NO_PAD.encode(bytes)]);
        } else {
            cmd.args(["-u", "SHEPRD_TMUX_REPORT"]);
        }
        self.run(cmd).map(drop)
    }

    /// Reads the currently stored `SHEPRD_TMUX_REPORT` for `id`, if present.
    pub fn read_report(&self, id: &TerminalId) -> Result<Option<AgentReport>> {
        let mut cmd = self.command();
        cmd.args([
            "show-environment",
            "-t",
            &Self::target(id)?,
            "SHEPRD_TMUX_REPORT",
        ]);
        let out = match self.run(cmd) {
            Ok(bytes) => bytes,
            Err(error) if super::missing(&error) || missing_env(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(parse_env_report(&String::from_utf8_lossy(&out)))
    }

    /// The PID of the process tmux started in this pane, the root from which
    /// the system process monitor finds all descendants.
    pub fn root_pid(&self, id: &TerminalId) -> Result<u32> {
        let mut cmd = self.command();
        cmd.args([
            "display-message",
            "-p",
            "-t",
            &format!("{}:", Self::target(id)?),
            "#{pane_pid}",
        ]);
        let out = self.run(cmd)?;
        std::str::from_utf8(&out)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .filter(|pid| *pid > 0)
            .ok_or(Error::Invalid)
    }
}

fn missing_env(error: &Error) -> bool {
    matches!(
        error,
        Error::Command(sheprd_client::Error::ScriptExit { stderr, .. })
            if stderr.contains("unknown variable:")
    )
}

pub(crate) fn parse_env_report(output: &str) -> Option<AgentReport> {
    let encoded = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("SHEPRD_TMUX_REPORT="))?;
    let bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    serde_json::from_slice(&bytes).ok()
}
