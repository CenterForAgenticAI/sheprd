//! `chat fork` and `chat resume` open tabs from saved conversations.
//! Read the thread or project index off the UI thread before starting a tab.

use super::{Watches, callers_pane, in_window, socket, start_code};
use crate::{
    chat::resume::{Resumable, Resume, Running, Scope, recently_closed, search, traces_pool},
    control::protocol::{
        Caller, ErrorCode, Response,
        chat::{MAX_RESUMABLE, MAX_RESUMABLE_TITLE, Reply, ResumableInfo},
    },
};
use gpui::App;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

/// How long Git and the index may take to answer.
const READ_WAIT: Duration = Duration::from_secs(10);

/// What `chat resume` asked.
pub(super) struct Asked {
    pub(super) cwd: Option<String>,
    pub(super) pane: Option<String>,
    pub(super) session: Option<String>,
    pub(super) search: Option<String>,
    pub(super) all: bool,
    pub(super) closed: bool,
}

/// Answers `asked` once the index has been read.
pub(super) fn serve(
    caller: Caller,
    asked: Asked,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let query = asked.search.unwrap_or_default();
    let closed = asked.closed;
    if closed && asked.session.is_some() {
        return incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            "--closed cannot be combined with SESSION",
        ));
    }
    if query.len() > 1024 || (!query.is_empty() && asked.session.is_some()) {
        return incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            "Search takes up to 1024 bytes and cannot be combined with SESSION",
        ));
    }
    let pane = asked.pane.or_else(|| callers_pane(&caller));
    let scope = match (asked.session, asked.all, asked.cwd) {
        (Some(session), _, _) => Scope::Named(session),
        (None, true, _) => Scope::All,
        (None, false, Some(cwd)) if Path::new(&cwd).is_absolute() => {
            Scope::Project(PathBuf::from(cwd))
        }
        (None, false, Some(_)) => {
            return incoming.respond(Response::error(
                ErrorCode::InvalidRequest,
                "--cwd takes an absolute path",
            ));
        }
        (None, false, None) => match project_of(&caller, pane.clone(), cx) {
            Ok(folder) => Scope::Project(folder),
            Err(response) => return incoming.respond(response),
        },
    };
    let Some(pool) = traces_pool(cx) else {
        return incoming.respond(Response::error(
            ErrorCode::Unsupported,
            "This computer keeps no session index. Check traces.enabled in settings.",
        ));
    };
    let found = Rc::new(RefCell::new(None));
    let slot = found.clone();
    let read_scope = scope.clone();
    let task = cx.background_executor().spawn(async move {
        if closed {
            recently_closed(&pool, &read_scope, &query)
        } else {
            search(&pool, &read_scope, &query, MAX_RESUMABLE)
        }
    });
    cx.spawn(async move |cx| {
        let rows = task.await;
        cx.update(|_| *slot.borrow_mut() = Some(rows));
    })
    .detach();
    watches.add(
        incoming,
        READ_WAIT,
        move |cx| {
            let rows = match found.borrow_mut().take()? {
                Ok(rows) => rows,
                Err(why) => {
                    return Some(Response::error(
                        ErrorCode::Failed,
                        format!("The session index could not be read: {why}"),
                    ));
                }
            };
            Some(match &scope {
                Scope::Named(session) => continue_session(&caller, session, rows, pane.clone(), cx),
                Scope::Project(_) | Scope::All => list(&caller, rows, cx),
            })
        },
        Response::error(ErrorCode::Timeout, "The session index was not read in time"),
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

fn list(caller: &Caller, rows: Vec<Resumable>, cx: &mut App) -> Response {
    in_window(caller, cx, |view, window, cx| {
        let sessions = rows
            .into_iter()
            .map(|row| ResumableInfo {
                closed_ms: row.closed_at,
                open_in: view
                    .chat_running_anywhere(&row.session, window, cx)
                    .map(|running| running.pane_id),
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
            .filter(|row| row.closed_ms.is_none() || row.open_in.is_none())
            .take(MAX_RESUMABLE)
            .collect();
        Response::Chat {
            reply: Reply::Resumable { sessions },
        }
    })
}

/// Starts nothing for a session a chat in any window already runs; else
/// continues it in a new background tab beside `pane`.
fn continue_session(
    caller: &Caller,
    session: &str,
    rows: Vec<Resumable>,
    pane: Option<String>,
    cx: &mut App,
) -> Response {
    in_window(caller, cx, |view, window, cx| {
        if !view.can_resume_chat() {
            return Response::error(
                ErrorCode::Unsupported,
                "This window cannot start a chat on this computer",
            );
        }
        let Some(row) = rows.into_iter().next() else {
            return Response::error(
                ErrorCode::NotFound,
                format!("No session {session} on this computer that a chat can continue"),
            );
        };
        let agent = row.agent.name().to_owned();
        if let Some(Running { pane_id, .. }) = view.chat_running_anywhere(&row.session, window, cx)
        {
            return Response::Chat {
                reply: Reply::AlreadyOpen { agent, pane_id },
            };
        }
        let resume = Resume::provider(row.session, PathBuf::from(row.cwd));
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

/// Wait for the private handoff before reporting a background launch.
pub(super) fn fork(
    caller: Caller,
    pane: Option<String>,
    entry: u64,
    incoming: socket::Incoming,
    cx: &mut App,
) {
    use crate::chat::fork::Error;
    fn refusal(error: Error) -> Response {
        Response::error(fork_code(&error), error.to_string())
    }

    let handle = match super::window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => return incoming.respond(response),
    };
    let task = handle.update(cx, |view, window, cx| {
        let pane = super::target_pane(&caller, pane, view, window, cx).ok_or(Error::Changed)?;
        view.fork_prompt(
            pane,
            sheprd_chat_protocol::EntryId(entry),
            false,
            incoming.liveness(),
            cx,
        )
    });
    let task = match task {
        Ok(Ok(task)) => task,
        Ok(Err(error)) => return incoming.respond(refusal(error)),
        Err(_) => {
            return incoming.respond(Response::error(ErrorCode::NoWindow, "The window closed"));
        }
    };
    cx.spawn(async move |_| {
        incoming.respond(match task.await {
            Ok(agent) => Response::Chat {
                reply: Reply::Started {
                    agent: agent.name().into(),
                },
            },
            Err(error) => refusal(error),
        });
    })
    .detach();
}

fn fork_code(error: &crate::chat::fork::Error) -> ErrorCode {
    use crate::chat::fork::Error;
    use sheprd_chat_protocol::thread::continuation::excerpt::Error as Excerpt;
    match error {
        Error::Start(start) => start_code(start),
        Error::Busy => ErrorCode::Busy,
        Error::Cancelled => ErrorCode::Timeout,
        Error::Changed | Error::Excerpt(Excerpt::Missing) => ErrorCode::NotFound,
        Error::Thread(_) | Error::Excerpt(Excerpt::Read(_)) => ErrorCode::Failed,
        Error::Provider
        | Error::Unsupported
        | Error::Excerpt(
            Excerpt::Empty | Excerpt::Guest | Excerpt::Trimmed | Excerpt::Unverified,
        ) => ErrorCode::Unsupported,
    }
}

#[cfg(test)]
mod tests;
