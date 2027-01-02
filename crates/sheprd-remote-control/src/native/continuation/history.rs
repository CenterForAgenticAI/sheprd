//! Project-scoped read-only history. No caller-supplied cwd or session
//! identifier is ever passed directly to a shell.
use super::{ApiError, Shared, context};
use serde::Serialize;
use sheprd_chat_protocol::{Agent, Transcript};
use sheprd_traces::{SavedChat, Store};
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub(super) struct Row {
    id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    snippet: Option<String>,
    agent: Agent,
    branch: Option<String>,
    folder: String,
    updated: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    closed_ms: Option<i64>,
    messages: i64,
    open: Option<String>,
    missing: bool,
}

// Switching agents preserves old segments in the same pane. Only the
// current session can satisfy a request to open that exact conversation.
pub(super) fn is_current(transcript: &Transcript, session: &str) -> bool {
    transcript.session.as_ref().is_some_and(|s| s.id == session)
}

pub(super) fn running(state: &Shared, session: &str) -> Option<String> {
    state.hub.layout().chats().find_map(|row| {
        state
            .hub
            .chat(&row.pane)?
            .read(|t| is_current(t, session))
            .then(|| row.pane.clone())
    })
}

fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![dir.to_owned()];
    if let Ok(output) = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["worktree", "list", "--porcelain", "-z"])
        .output()
        && output.status.success()
    {
        for root in String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter_map(|s| s.strip_prefix("worktree "))
            .take(256)
        {
            let path = PathBuf::from(root);
            if path.is_absolute() && !roots.contains(&path) {
                roots.push(path)
            }
        }
    }
    roots
}

fn index() -> Result<Store, ApiError> {
    let failed = || ApiError::Invalid("Session history is unavailable on this computer.");
    if !sheprd_traces::Settings::load()
        .map_err(|_| failed())?
        .enabled
    {
        return Err(failed());
    }
    let path = sheprd_traces::path().ok_or_else(failed)?;
    let store = Store::open_read_only(&path)
        .map_err(|_| failed())?
        .ok_or_else(failed)?;
    Ok(store)
}

/// A search can find a session older than any recent page. Re-check its
/// host and project by index ID before reading any messages.
pub(super) fn select(dir: &Path, id: &str) -> Result<(SavedChat, context::Context), ApiError> {
    let store = index()?;
    let failed = |_| ApiError::Invalid("Session history is unavailable on this computer.");
    let session = store
        .conversation(id, &folders(dir))
        .map_err(failed)?
        .ok_or(ApiError::NotFound)?;
    let (events, omitted) = store.conversation_messages(&session).map_err(failed)?;
    let mut ctx = context::indexed(&events);
    ctx.omitted += usize::from(omitted);
    Ok((session, ctx))
}

pub(super) fn read(
    state: &Shared,
    dir: &Path,
    query: &str,
    closed: bool,
) -> Result<Vec<Row>, ApiError> {
    let store = index()?;
    let roots = folders(dir);
    let sessions = store
        .conversations(
            Some(&roots),
            query,
            None,
            closed,
            if closed {
                sheprd_traces::MAX_LIMIT
            } else {
                200
            },
        )
        .map_err(|_| ApiError::Invalid("Session history is unavailable on this computer."))?;
    let mut rows = Vec::new();
    for session in sessions {
        let agent = session.agent;
        let cwd = &session.cwd;
        let open = running(state, &session.session);
        if closed && open.is_some() {
            continue;
        }
        rows.push(Row {
            open,
            closed_ms: session.closed_at,
            id: session.id,
            snippet: session
                .snippet
                .map(|text| sheprd_client::text::safe_text(&text, 180)),
            title: session
                .title
                .unwrap_or_else(|| agent.display_name().into())
                .chars()
                .take(120)
                .collect(),
            agent,
            branch: session.branch,
            folder: Path::new(cwd)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            updated: session.updated_at,
            messages: session.messages,
            missing: !Path::new(cwd).is_dir(),
        });
        if rows.len() == 200 {
            break;
        }
    }
    Ok(rows)
}

pub(super) fn verify(dir: &Path, path: &Path, session: &str, agent: Agent) -> Result<(), ApiError> {
    let missing =
        || ApiError::Invalid("Original session or folder unavailable. Use a handoff instead.");
    let cwd = path.canonicalize().map_err(|_| missing())?;
    if !cwd.is_dir() || !folders(dir).iter().any(|root| cwd.starts_with(root)) {
        return Err(missing());
    }
    let rows = index()?
        .conversations(
            Some(&folders(dir)),
            "",
            Some(session),
            false,
            sheprd_traces::MAX_LIMIT,
        )
        .map_err(|_| missing())?;
    if rows.len() != 1 || rows[0].agent != agent || Path::new(&rows[0].cwd) != path {
        return Err(missing());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_client::herdr::AgentKind;
    use sheprd_traces::Session;

    fn allowed(session: &Session, host: &str, roots: &[PathBuf]) -> Option<Agent> {
        SavedChat::imported(session, host, Some(roots)).map(|s| s.agent)
    }

    #[test]
    fn history_only_restores_local_antigravity_sessions_in_the_project() -> std::io::Result<()> {
        let project = std::path::absolute("project")?;
        let roots = std::slice::from_ref(&project);
        let mut session = Session {
            id: "trace".into(),
            host_id: "local".into(),
            host: "machine".into(),
            agent: AgentKind::Antigravity,
            native_id: "saved-id".into(),
            user: String::new(),
            title: None,
            model: None,
            cwd: Some(project.join("worktree").display().to_string()),
            branch: None,
            agent_version: None,
            started_at: None,
            updated_at: None,
            messages: 2,
            user_messages: 1,
            tool_calls: 0,
            errors: 0,
            tokens_in: 0,
            tokens_out: 0,
            visibility: Default::default(),
        };
        assert_eq!(allowed(&session, "local", roots), Some(Agent::Antigravity));
        assert_eq!(allowed(&session, "peer", roots), None);
        assert_eq!(allowed(&session, "local", &[project.join("work")]), None);
        session.cwd = Some(project.join("../outside").display().to_string());
        assert_eq!(allowed(&session, "local", roots), None);
        session.cwd = Some("project/worktree".into());
        assert_eq!(
            allowed(&session, "local", &[PathBuf::from("project")]),
            None
        );
        session.cwd = Some(project.display().to_string());
        session.native_id = "-flag".into();
        assert_eq!(allowed(&session, "local", roots), None);
        Ok(())
    }
}
