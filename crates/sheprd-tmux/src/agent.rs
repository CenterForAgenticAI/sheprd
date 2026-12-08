//! A chat publishes its own status to the owning tmux session, so a closed
//! or detached view does not interrupt status updates.
use super::{Error, Result, Tmux, URL_SAFE_NO_PAD};
use base64::Engine as _;
use sheprd_backend::{AgentStatus, TerminalId};

const SAVED_REPORT_FORMAT: &str = "#{pane_dead}|#{SHEPRD_TMUX_REPORT}|#{?#{m/r:[[:cntrl:]|],#{pane_current_command}},,#{pane_current_command}}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedReport {
    pub(crate) dead: bool,
    pub(crate) report: AgentReport,
    pub(crate) program: String,
}

impl SavedReport {
    /// Whether this report belongs to a live `sheprd-acp` process that still
    /// owns the pane's foreground (matching `crate::record`). A stale report
    /// left behind after `sheprd-acp` was killed without cleanup will no longer
    /// have `sheprd-acp` as the live foreground command and may be replaced or
    /// cleared by subsequent OSC 7501 updates.
    pub(crate) fn is_active_acp(&self) -> bool {
        !self.dead && !self.report.is_osc_report() && is_acp_program(&self.program)
    }
}

pub(crate) fn is_acp_program(program: &str) -> bool {
    matches!(program, "sheprd-acp" | "herdr-acp")
}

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
        Ok(self.read_saved_report(id)?.map(|saved| saved.report))
    }

    pub(crate) fn read_saved_report(&self, id: &TerminalId) -> Result<Option<SavedReport>> {
        let mut cmd = self.command();
        cmd.args([
            "display-message",
            "-p",
            "-t",
            &format!("{}:", Self::target(id)?),
            SAVED_REPORT_FORMAT,
        ]);
        let out = match self.run(cmd) {
            Ok(bytes) => bytes,
            Err(error) if super::missing(&error) => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(parse_saved_report(&String::from_utf8_lossy(&out)))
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

pub(crate) fn parse_saved_report(output: &str) -> Option<SavedReport> {
    let line = output.lines().next()?.trim_end_matches(['\r', '\n']);
    let mut fields = line.splitn(3, '|');
    let dead = fields.next()? == "1";
    let encoded = fields.next()?;
    if encoded.is_empty() {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    let report = serde_json::from_slice(&bytes).ok()?;
    let program = fields.next()?.to_owned();
    Some(SavedReport {
        dead,
        report,
        program,
    })
}
