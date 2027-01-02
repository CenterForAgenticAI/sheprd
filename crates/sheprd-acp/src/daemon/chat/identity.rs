//! Resolve a missing native session only from this thread's active segment.

use std::{io, path::Path};

use sheprd_chat_protocol::{Agent, Transcript, thread};
use sheprd_daemon::protocol::ChatRecord;

use super::{Error, Result};

/// A one-off answer temporarily changes the displayed harness. The thread
/// still owns the session that a daemon restart must continue.
pub(super) fn snapshot(transcript: &Transcript) -> (Option<Agent>, Option<String>) {
    let current = transcript.thread.as_ref().and_then(thread::Thread::current);
    let agent = current
        .map(|segment| segment.agent)
        .or_else(|| transcript.harnesses.as_ref()?.current);
    let session = transcript
        .session
        .as_ref()
        .map(|session| session.id.clone())
        .or_else(|| current?.session.clone());
    (agent, session)
}

/// A reboot can fall between the worker's thread write and the daemon's
/// SQLite update. Never borrow the ID of an earlier agent or another folder.
pub(in crate::daemon) fn recover(record: &mut ChatRecord, dir: Option<&Path>) -> Result<()> {
    if record.agent != Agent::Moltis || record.session_id.is_some() {
        return Ok(());
    }
    let Some(dir) = dir.map(Path::to_owned).or_else(thread::threads_dir) else {
        return Ok(());
    };
    let saved = match thread::Record::read(&thread::record_path(&dir, &record.thread_id)) {
        Ok(saved) => saved,
        Err(thread::Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(Error::Handshake(e.to_string())),
    };
    let cwd = Path::new(&record.cwd);
    if saved.thread.id != record.thread_id
        || (saved.cwd != cwd && cwd.canonicalize().as_ref().ok() != Some(&saved.cwd))
    {
        return Err(Error::Handshake(
            "saved Lumen thread does not match this workspace".into(),
        ));
    }
    if let Some(current) = saved.thread.current()
        && current.agent == record.agent
    {
        record.session_id.clone_from(&current.session);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::WorkerTracker;
    use sheprd_chat_protocol::{Agent, Change, Harnesses, SessionInfo, Transcript, thread};

    #[test]
    fn one_off_agent_cannot_take_over_the_chats_resume_id() {
        let id = thread::ThreadId::random();
        let mut tracker = WorkerTracker::new(id);
        let mut transcript = Transcript::new("Lumen");
        let mut thread = thread::Thread::new(id, Agent::Moltis);
        thread.opened("lumen-session");
        transcript.thread = Some(thread);
        transcript.harnesses = Some(Harnesses {
            current: Some(Agent::Codex),
            available: vec![Agent::Codex, Agent::Moltis],
        });
        let between = tracker.apply_snapshot(&transcript);
        assert_eq!(between.agent, Some(Agent::Moltis));
        assert_eq!(between.session_id.as_deref(), Some("lumen-session"));
        let Some(thread) = &mut transcript.thread else {
            panic!("missing thread")
        };
        thread.switch(Agent::Codex, None);
        let switched = tracker.apply_snapshot(&transcript);
        assert_eq!(switched.agent, Some(Agent::Codex));
        assert!(switched.session_id.is_none());
    }

    #[test]
    fn switching_agents_cannot_carry_the_previous_session_id() {
        let mut tracker = WorkerTracker::new(thread::ThreadId::random());
        let mut transcript = Transcript::new("Codex");
        let mut harnesses = Harnesses {
            current: Some(Agent::Codex),
            available: vec![Agent::Codex, Agent::Moltis],
        };
        transcript.harnesses = Some(harnesses.clone());
        transcript.session = Some(SessionInfo {
            id: "codex-session".into(),
            restored_entries: Default::default(),
            can_steer: false,
            continued: None,
            cwd: None,
            title: None,
        });
        let initial = tracker.apply_snapshot(&transcript);
        assert_eq!(initial.agent, Some(Agent::Codex));
        assert_eq!(initial.session_id.as_deref(), Some("codex-session"));
        harnesses.current = Some(Agent::Moltis);
        let Some(switched) = tracker.apply_change(Change::Harnesses {
            harnesses: Some(harnesses),
        }) else {
            panic!("missing harness update");
        };
        assert_eq!(switched.agent, Some(Agent::Moltis));
        assert!(switched.session_id.is_none());
    }
}
