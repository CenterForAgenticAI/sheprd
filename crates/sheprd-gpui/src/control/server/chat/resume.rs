//! `chat resume`: the earlier sessions of a project a chat can continue,
//! and continuing one, as a chat's `/resume` does. Listing one project's
//! sessions waits for Git to name its worktrees, off the UI thread.

use super::{Watches, callers_pane, in_window, socket, start_code};
use crate::{
    SheprdWindow,
    chat::resume::{Resumable, Resume, project_folders, resumable},
    control::protocol::{
        Caller, ErrorCode, Response,
        chat::{MAX_RESUMABLE, MAX_RESUMABLE_TITLE, Reply, ResumableInfo},
    },
    traces::service::Status,
};
use gpui::App;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

/// How long Git may take to list the project's worktrees.
const GIT_WAIT: Duration = Duration::from_secs(10);

/// What `chat resume` asked.
pub(super) struct Asked {
    pub(super) cwd: Option<String>,
    pub(super) pane: Option<String>,
    pub(super) session: Option<String>,
    pub(super) all: bool,
}

/// Answers `asked`, parking a project's list until Git answers.
pub(super) fn serve(
    caller: Caller,
    asked: Asked,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let pane = asked.pane.or_else(|| callers_pane(&caller));
    if let Some(session) = asked.session {
        incoming.respond(continue_session(&caller, &session, pane, cx));
        return;
    }
    if asked.all {
        incoming.respond(list(&caller, None, cx));
        return;
    }
    let folder = match asked.cwd {
        Some(cwd) if Path::new(&cwd).is_absolute() => Ok(PathBuf::from(cwd)),
        Some(_) => Err(Response::error(
            ErrorCode::InvalidRequest,
            "--cwd takes an absolute path",
        )),
        None => project_of(&caller, pane, cx),
    };
    let folder = match folder {
        Ok(folder) => folder,
        Err(response) => return incoming.respond(response),
    };
    let found = Rc::new(RefCell::new(None));
    let slot = found.clone();
    let task = cx
        .background_executor()
        .spawn(async move { project_folders(&folder) });
    cx.spawn(async move |cx| {
        let folders = task.await;
        cx.update(|_| *slot.borrow_mut() = Some(folders));
    })
    .detach();
    watches.add(
        incoming,
        GIT_WAIT,
        move |cx| {
            let folders = found.borrow_mut().take()?;
            Some(list(&caller, Some(&folders), cx))
        },
        Response::error(ErrorCode::Timeout, "Git did not list the project in time"),
        cx,
    );
}

/// The folder of `pane`, else of the window's focused pane.
fn project_of(caller: &Caller, pane: Option<String>, cx: &mut App) -> Result<PathBuf, Response> {
    let handle = super::super::window_for(caller, cx)?;
    handle
        .read_with(cx, |view, _| {
            let key = pane.or_else(|| view.live.snapshot.as_ref()?.focused_pane_id.clone());
            key.and_then(|key| view.pane_folder(&key))
        })
        .map_err(|_| Response::error(ErrorCode::NoWindow, "The window closed"))?
        .ok_or_else(|| Response::error(ErrorCode::NotFound, "The pane has no folder; pass --cwd"))
}

/// This computer's sessions that ran in one of `folders`, or anywhere.
fn rows(view: &SheprdWindow, folders: Option<&[PathBuf]>) -> Result<Vec<Resumable>, Response> {
    match &view.traces.status {
        Status::Starting => Err(Response::error(
            ErrorCode::Busy,
            "Sheprd is still reading the session index",
        )),
        Status::Failed(why) => Err(Response::error(
            ErrorCode::Failed,
            format!("The session index could not be read: {why}"),
        )),
        Status::Ready(snapshot) => Ok(resumable(
            &snapshot.sessions,
            snapshot.local_host.as_deref(),
            folders,
        )),
    }
}

fn list(caller: &Caller, folders: Option<&[PathBuf]>, cx: &mut App) -> Response {
    in_window(caller, cx, |view, _, _| {
        let rows = match rows(view, folders) {
            Ok(rows) => rows,
            Err(response) => return response,
        };
        let sessions = rows
            .into_iter()
            .take(MAX_RESUMABLE)
            .map(|row| ResumableInfo {
                open_in: view.chat_running(&row.session),
                session_id: row.session,
                agent: row.agent.name().to_owned(),
                cwd: row.cwd,
                branch: row.branch,
                title: row
                    .title
                    .map(|title| title.chars().take(MAX_RESUMABLE_TITLE).collect()),
                messages: row.messages,
                updated_ms: row.updated_at,
            })
            .collect();
        Response::Chat {
            reply: Reply::Resumable { sessions },
        }
    })
}

/// Shows nothing and starts nothing for a session a chat already runs;
/// else continues it in a new background tab beside `pane`.
fn continue_session(
    caller: &Caller,
    session: &str,
    pane: Option<String>,
    cx: &mut App,
) -> Response {
    in_window(caller, cx, |view, _, cx| {
        if !view.can_resume_chat() {
            return Response::error(
                ErrorCode::Unsupported,
                "This window cannot start a chat on this computer",
            );
        }
        let row = match rows(view, None) {
            Ok(rows) => rows.into_iter().find(|row| row.session == session),
            Err(response) => return response,
        };
        let Some(row) = row else {
            return Response::error(
                ErrorCode::NotFound,
                format!("No session {session} on this computer that a chat can continue"),
            );
        };
        let agent = row.agent.name().to_owned();
        if let Some(pane_id) = view.chat_running(&row.session) {
            return Response::Chat {
                reply: Reply::AlreadyOpen { agent, pane_id },
            };
        }
        let resume = Resume {
            session: row.session,
            cwd: PathBuf::from(row.cwd),
        };
        match view.start_resumed_chat(row.agent, pane.as_deref(), resume, false, cx) {
            Ok(()) => {
                cx.notify();
                Response::Chat {
                    reply: Reply::Started { agent },
                }
            }
            Err(error) => Response::error(start_code(&error), error.to_string()),
        }
    })
}
