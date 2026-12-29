//! `teleport --to auto`, `--yes`, `status` and `cancel`: a worktree's agent
//! asks for its own worktree to move. The app decides within the person's
//! settings; a command that opens the dialog, or only asks, never moves
//! anything.
use super::{Source, find, flows, host_index};
use crate::{
    SheprdWindow,
    control::protocol::{
        Caller, ErrorCode, Response,
        work::{AutoTeleport, Reply, TeleportState, teleport::DECIDE_WAIT_SECONDS},
    },
    control::server::{Watches, socket, window_for},
    i18n::errors::Localize,
    teleport::{
        Place,
        auto::{self, Deciding, Full, Subject, Terms},
        host_for,
    },
};
use gpui::{App, Context, Window};
use sheprd_chat_protocol::EndpointId;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A command that waits for the app to decide.
pub(crate) struct Asking {
    what: Box<What>,
}

impl std::fmt::Debug for Asking {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match &*self.what {
            What::Describe(_) => "Describe",
            What::Dialog(_) => "Dialog",
            What::Move { .. } => "Move",
        };
        formatter.debug_tuple("Asking").field(&what).finish()
    }
}

enum What {
    /// `--dry-run`.
    Describe(Deciding),
    /// No `--yes`: the dialog opens on the host decided on.
    Dialog(Deciding),
    /// `--yes` without `--when-idle`: until it starts or is refused. The move
    /// starts only while `_waits` is held, so not once this gave up.
    Move {
        id: u64,
        subject: Subject,
        _waits: Arc<()>,
    },
}

/// What a request gets now, or later.
pub(super) enum Asked {
    Now(Response),
    Later(Asking),
}

fn refused(message: impl Into<String>) -> Response {
    Response::error(ErrorCode::InvalidRequest, message)
}

/// Queues the move, or starts deciding.
pub(super) fn ask<'a>(
    view: &mut SheprdWindow,
    caller: impl Into<Source<'a>>,
    request: AutoTeleport,
    cx: &mut Context<SheprdWindow>,
) -> Asked {
    match begin(view, caller.into(), request, cx) {
        Ok(asked) => asked,
        Err(response) => Asked::Now(response),
    }
}

fn begin(
    view: &mut SheprdWindow,
    caller: Source<'_>,
    request: AutoTeleport,
    cx: &mut Context<SheprdWindow>,
) -> Result<Asked, Response> {
    let AutoTeleport {
        host,
        when_idle,
        yes,
        dry_run,
    } = request;
    if when_idle && !yes {
        return Err(refused(
            "--when-idle needs --yes: nobody may be there to confirm a dialog later",
        ));
    }
    let subject = subject(view, caller, cx)?;
    let host = match host {
        None => None,
        Some(host) => {
            let index = host_index(view, &host)?;
            let endpoint = &view.endpoints[index];
            if endpoint.id == subject.place.endpoint_id {
                return Err(refused(format!(
                    "The worktree is already on {}",
                    endpoint.label
                )));
            }
            Some((endpoint.id.clone(), endpoint.label.clone()))
        }
    };
    if !view.config.teleport.auto_moves {
        return Err(refused(auto::Reason::from(auto::Stay::Off).localize()));
    }
    if let Some((id, label)) = &host
        && view.config.teleport.refuses(id)
    {
        let host = label.clone();
        return Err(refused(auto::Reason::NotAllowed { host }.localize()));
    }
    let waits = Arc::new(());
    let terms = Terms {
        host,
        when_idle,
        command: (!when_idle).then(|| Arc::downgrade(&waits)),
    };
    if dry_run || !yes {
        let deciding = Deciding::start(view, subject, terms, cx);
        let what = if dry_run {
            What::Describe(deciding)
        } else {
            What::Dialog(deciding)
        };
        return Ok(Asked::Later(Asking {
            what: Box::new(what),
        }));
    }
    let to = terms
        .host
        .as_ref()
        .map_or_else(|| "a less busy host".to_owned(), |(_, label)| label.clone());
    if !when_idle && !view.auto_move_idle(&subject, cx) {
        return Err(refused(auto::Reason::Working.localize()));
    }
    let branch = subject.branch.clone();
    let id = view
        .queue_auto_move(subject.clone(), terms, cx)
        .map_err(|full| match full {
            Full::Already => Response::error(
                ErrorCode::Busy,
                "This worktree has an automatic move already; see `sheprd teleport status`",
            ),
            Full::Queue => Response::error(ErrorCode::Busy, "Too many automatic moves wait"),
        })?;
    if when_idle {
        return Ok(Asked::Now(Response::done(format!(
            "Queued: {branch} moves to {to} once every agent in its worktree is idle, if there is still reason to. The first time, Sheprd asks the person whether work may move to that host. End your turn now; this chat is told how it went and goes on there or here. It is dropped after 30 minutes or when Sheprd quits, which this chat hears once Sheprd runs again. `sheprd teleport cancel` drops it."
        ))));
    }
    Ok(Asked::Later(Asking {
        what: Box::new(What::Move {
            id,
            subject,
            _waits: waits,
        }),
    }))
}

/// The caller's worktree and the chat it runs in, which is the only one it
/// may move: a chat is told how it went, and nothing else could go on there.
fn subject(view: &SheprdWindow, caller: Source<'_>, cx: &App) -> Result<Subject, Response> {
    let found = find(view, caller)?;
    let endpoint = &view.endpoints[found.index];
    let tree = found
        .workspace
        .worktree
        .as_ref()
        .filter(|tree| tree.linked)
        .ok_or_else(|| refused("Teleport moves a linked worktree, not a main checkout"))?;
    let branch = found
        .workspace
        .branch
        .clone()
        .ok_or_else(|| refused("The worktree is not on a branch"))?;
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "Teleport needs Sheprd on Linux or macOS",
        ));
    }
    let host = host_for(&endpoint.connection.target).map_err(|error| refused(error.localize()))?;
    let asker = chat(view, caller, &found, cx).ok_or_else(|| {
        refused("Only an agent in a Sheprd chat can move its worktree by itself; run `sheprd teleport --to HOST` for the dialog")
    })?;
    Ok(Subject {
        scope: crate::browser::scope(endpoint),
        place: Place {
            endpoint_id: endpoint.id.clone(),
            label: endpoint.label.clone(),
            host,
        },
        workspace: found.workspace.id.clone(),
        branch,
        repo_key: tree.key.clone(),
        repo_label: tree.label.clone(),
        asker,
    })
}

/// The chat the caller runs in, if it is one of the worktree it `found`.
fn chat(
    view: &SheprdWindow,
    caller: Source<'_>,
    found: &super::Found<'_>,
    cx: &App,
) -> Option<EndpointId> {
    let (pane, terminal) = match caller {
        Source::Local(caller) => (caller.pane_id.as_deref(), caller.terminal_id.as_deref()),
        Source::Remote { terminal, .. } => (None, Some(terminal)),
    };
    view.chat_of_caller(found.index, &found.workspace.id, pane, terminal, cx)
}

impl Asking {
    /// The answer, once there is one.
    pub(super) fn poll<'a>(
        &mut self,
        view: &mut SheprdWindow,
        caller: impl Into<Source<'a>>,
        window: &mut Window,
        cx: &mut Context<SheprdWindow>,
    ) -> Option<Response> {
        match &mut *self.what {
            What::Describe(deciding) => {
                let decided = deciding.poll(view, Instant::now(), cx)?;
                let idle = view.auto_move_idle(deciding.subject(), cx);
                Some(Response::Work {
                    reply: Reply::TeleportDecision {
                        decision: deciding.describe(decided, idle),
                    },
                })
            }
            What::Dialog(deciding) => Some(match deciding.poll(view, Instant::now(), cx)? {
                // The person confirms this one in the dialog, whatever they
                // have said about moves without it.
                Err(auto::Reason::Stay(auto::Stay::NotAnswered { endpoint_id, .. }))
                    if view.menu.page.is_none() =>
                {
                    let id = view.auto_move_offered(deciding.subject(), endpoint_id);
                    flows::teleport(view, caller, &id, window, cx)
                }
                Err(reason) => refused(reason.for_agent()),
                Ok(_) if view.menu.page.is_some() => Response::error(
                    ErrorCode::WindowBusy,
                    "A dialog is open in the window; close it first",
                ),
                Ok((id, _)) => {
                    let id = view.auto_move_offered(deciding.subject(), id);
                    flows::teleport(view, caller, &id, window, cx)
                }
            }),
            What::Move { id, subject, .. } => {
                let found = auto::status(&subject.scope, &subject.workspace, cx);
                let Some((_, now)) = found.filter(|(found, _)| found == id) else {
                    return Some(refused("The move was dismissed"));
                };
                let to = now.to.unwrap_or_default();
                match now.state {
                    TeleportState::Queued | TeleportState::Deciding => None,
                    TeleportState::Moving | TeleportState::Moved => Some(Response::done(format!(
                        "Moving {} to {to}; `sheprd teleport status` follows it",
                        now.worktree
                    ))),
                    TeleportState::Stayed => Some(refused(now.detail.unwrap_or_default())),
                }
            }
        }
    }
}

/// Answers a local caller, parked while the app decides.
pub(super) fn serve(
    caller: Caller,
    request: AutoTeleport,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => return incoming.respond(response),
    };
    if request.waits() && watches.full() {
        return incoming.respond(Response::error(
            ErrorCode::Busy,
            "Too many requests are waiting",
        ));
    }
    let gone = || Response::error(ErrorCode::NoWindow, "The window closed");
    let asked = handle
        .update(cx, |view, _, cx| ask(view, &caller, request, cx))
        .unwrap_or_else(|_| Asked::Now(gone()));
    let mut asking = match asked {
        Asked::Now(response) => return incoming.respond(response),
        Asked::Later(asking) => asking,
    };
    watches.add(
        incoming,
        Duration::from_secs(DECIDE_WAIT_SECONDS),
        move |cx| {
            handle
                .update(cx, |view, window, cx| {
                    asking.poll(view, &caller, window, cx)
                })
                .unwrap_or_else(|_| Some(gone()))
        },
        Response::error(
            ErrorCode::Timeout,
            "The hosts were not read in time, so nothing moves; try again later",
        ),
        cx,
    );
}

pub(super) fn status<'a>(view: &SheprdWindow, caller: impl Into<Source<'a>>, cx: &App) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let scope = crate::browser::scope(&view.endpoints[found.index]);
    Response::Work {
        reply: Reply::TeleportMove {
            moving: auto::status(&scope, &found.workspace.id, cx).map(|(_, moving)| moving),
        },
    }
}

pub(super) fn cancel<'a>(
    view: &SheprdWindow,
    caller: impl Into<Source<'a>>,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    let caller = caller.into();
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let scope = crate::browser::scope(&view.endpoints[found.index]);
    let by = chat(view, caller, &found, cx);
    let known = auto::status(&scope, &found.workspace.id, cx);
    match known {
        Some((id, now)) if auto::cancel(id, by.as_ref(), cx) => Response::done(match now.state {
            TeleportState::Moving => format!(
                "Stopping the move of {}; if its work already runs there, it stays there",
                now.worktree
            ),
            _ => format!("Cancelled the move of {}", now.worktree),
        }),
        _ => super::not_found("This worktree has no automatic move to cancel"),
    }
}
