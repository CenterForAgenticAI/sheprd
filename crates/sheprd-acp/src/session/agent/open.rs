//! Choose how to open the requested ACP session after initialization or sign-in.

use acp::v1 as wire;
use sheprd_chat_protocol::NoticeLevel;

use crate::session::{Pending, Session, Update, harness::Replay};

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn open_session(&mut self, can_load: bool) {
        let cwd = self.config.cwd.clone();
        match self.config.load.clone() {
            Some(id) if can_load => {
                let id = wire::SessionId::new(id);
                self.acp_session = Some(id.clone());
                self.loading = Some(Replay::after(&self.transcript));
                self.request(
                    "session/load",
                    &wire::LoadSessionRequest::new(id, cwd).mcp_servers(self.mcp_servers()),
                    Pending::LoadSession,
                );
            }
            // Prefer load when available. A resume-only provider keeps
            // the same session, with display history from our checkpoint.
            Some(id) if self.can_resume_session => {
                let id = wire::SessionId::new(id);
                self.acp_session = Some(id.clone());
                self.request(
                    "session/resume",
                    &wire::ResumeSessionRequest::new(id, cwd).mcp_servers(self.mcp_servers()),
                    Pending::LoadSession,
                );
            }
            Some(id) if self.config.require_load => {
                self.fail(&format!(
                    "{} cannot continue session {id}, so no new session was started.",
                    self.config.agent
                ));
            }
            load => {
                if load.is_some() {
                    self.thread.resume_failed();
                    let notice = self.projector.notice(
                        NoticeLevel::Warning,
                        "This agent cannot continue a session; starting a new one.",
                    );
                    self.emit(notice);
                }
                self.request(
                    "session/new",
                    &wire::NewSessionRequest::new(cwd).mcp_servers(self.mcp_servers()),
                    Pending::NewSession,
                );
            }
        }
    }

    /// The MCP servers an ACP agent's session gets: the one reading the
    /// chat's thread and those the chat was started with, when the agent
    /// takes them in its session.
    pub(super) fn mcp_servers(&self) -> Vec<wire::McpServer> {
        self.config.given.in_session()
    }
}
