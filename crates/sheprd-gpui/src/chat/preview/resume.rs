//! The `resume` case: the `/resume` picker open over a chat, listing four
//! earlier sessions of its project from a fixture traces index, the first
//! of them the chat's own, marked as open.

use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use sheprd_chat_protocol::{SessionInfo, Transcript};
use sheprd_client::herdr::AgentKind;
use sheprd_traces::{Session, Visibility};

use crate::{
    SheprdWindow,
    traces::service::{Snapshot, Status},
};

const HOST: &str = "preview-mac"; // i18n: data
const FOLDER: &str = "/work/sheprd"; // i18n: data

/// The chat runs the newest session, in the project's main checkout.
pub(super) fn transcript(transcript: &mut Transcript) {
    transcript.session = Some(SessionInfo {
        can_steer: false,
        continued: None,
        cwd: Some(FOLDER.into()),
        id: "7f1c2a90-0d1e-4c55-9b0a-3c4e5f6a7b8c".into(), // i18n: data
        title: None,
    });
}

fn session(
    native_id: &str,
    agent: AgentKind,
    (cwd, branch): (&str, &str),
    title: &str,
    messages: i64,
    minutes_ago: i64,
) -> Session {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(0));
    let updated = now - minutes_ago * 60_000;
    Session {
        id: format!("{HOST}:{native_id}"),
        host_id: HOST.into(),
        host: "mac".into(), // i18n: data
        agent,
        native_id: native_id.into(),
        user: "me@mac".into(), // i18n: data
        title: Some(title.into()),
        model: None,
        cwd: Some(cwd.into()),
        branch: Some(branch.into()),
        agent_version: None,
        started_at: Some(updated),
        updated_at: Some(updated),
        messages,
        user_messages: messages / 3,
        tool_calls: 0,
        errors: 0,
        tokens_in: 0,
        tokens_out: 0,
        visibility: Visibility::Private,
    }
}

/// The index the picker reads.
pub(super) fn seed(view: &mut SheprdWindow) {
    let worktree = "/work/sheprd/.worktrees/chat-rail"; // i18n: data
    let sessions = vec![
        session(
            "7f1c2a90-0d1e-4c55-9b0a-3c4e5f6a7b8c",
            AgentKind::Claude,
            (FOLDER, "main"),
            "Add /resume to the chat composer", // i18n: data
            42,
            3,
        ),
        session(
            "019a3b2c-4d5e-7f60-8a9b-0c1d2e3f4a5b",
            AgentKind::Codex,
            (worktree, "feat/chat-rail"),
            "List pull requests in the chat rail", // i18n: data
            128,
            95,
        ),
        session(
            "c3d4e5f6-a7b8-4c9d-8e0f-1a2b3c4d5e6f",
            AgentKind::Claude,
            ("/work/sheprd/crates/sheprd-acp", "main"),
            "Why does the restored chat lose its draft?", // i18n: data
            17,
            60 * 26,
        ),
        session(
            "d4e5f6a7-b8c9-4d0e-9f1a-2b3c4d5e6f7a",
            AgentKind::Claude,
            ("/elsewhere/website", "main"),
            "Another project, not listed", // i18n: data
            9,
            30,
        ),
    ];
    view.traces.status = Status::Ready(Arc::new(Snapshot {
        sessions,
        local_host: Some(HOST.into()),
        ..Default::default()
    }));
}
