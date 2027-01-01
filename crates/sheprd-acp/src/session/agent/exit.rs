//! What becomes of the chat when its agent's process ends.

use super::*;

impl<R: FnMut(Update)> Session<R> {
    pub(in crate::session) fn exited(&mut self, code: Option<i32>, stderr: &[String]) {
        let timed = self.time_limit.agent_gone();
        let sent = timed.then(|| self.sent_meanwhile());
        let summary = match code {
            _ if timed => format!("{} was stopped: its time is up.", self.config.agent),
            Some(5) if self.config.harness == Some(Agent::Muse) && self.acp_session.is_none() => {
                "Muse Code could not start ACP. Check `muse acp --help` on this host and verify ACP is enabled for your build.".to_owned()
            }
            Some(0) => format!("{} exited.", self.config.agent),
            Some(code) => format!("{} exited with status {code}.", self.config.agent),
            None => format!("{} was stopped.", self.config.agent),
        };
        let mut message = summary.clone();
        if !stderr.is_empty() && code != Some(0) {
            message.push('\n');
            message.push_str(&stderr.join("\n"));
        }
        self.asked.clear();
        self.end_agent_text();
        self.drop_guests(sheprd_chat_protocol::Rejection::NotReady);
        let pending: Vec<PermissionId> = self.transcript.permissions.iter().map(|p| p.id).collect();
        for id in pending {
            self.emit(Change::PermissionResolved { id });
        }
        self.cancel_sign_in();
        self.pending.clear();
        self.pending_model = None;
        self.pending_switch = None;
        self.finish_budget(None);
        self.recovery.clear();
        self.turn = None;
        self.watchdog.clear();
        self.ready = false;
        if self.transcript.turn.is_some() {
            self.emit(Change::Turn { turn: None });
        }
        self.clear_queue(timed);
        let gone = project::kill_all(&self.transcript, now_ms());
        self.emit_all(gone);
        let level = if code == Some(0) {
            NoticeLevel::Info
        } else {
            NoticeLevel::Error
        };
        // One stopped for its time said so already.
        if !timed {
            let notice = self.projector.notice(level, message);
            self.emit(notice);
        }
        let restarts = self.restarts();
        self.status(Status::Exited {
            message: summary,
            restarts,
        });
        self.keep_entries();
        if let Some(sent) = sent {
            self.go_on_with(&sent);
        }
    }
}
