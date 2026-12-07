//! App-kept worktree commands use the same host-scoped dialogs as the menu.
use super::{
    super::window_for, Source, Watches, find, flows::bring_forward, not_found, selected_workspace,
    socket,
};
use crate::{
    SheprdWindow,
    control::protocol::{
        Caller, ErrorCode, Response,
        work::{CREATE_WAIT_SECONDS, Reply, WorktreeInfo},
    },
    core_terminals::Host,
    menu::{KeptAnswer, KeptCreated, KeptNotMade, Page, WorkspaceAction},
};
use gpui::{App, Context, Point, Window};
use std::{
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    time::Duration,
};

pub(super) enum Dialog {
    /// The branch, the backend, and the base to start from.
    Create(
        Option<String>,
        Option<sheprd_backend::WorktreeBackend>,
        Option<String>,
    ),
    Open,
    Delete,
}

pub(super) fn list<'a>(view: &SheprdWindow, caller: impl Into<Source<'a>>) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let endpoint = &view.endpoints[found.index];
    let sessions = view.sessions(found.index);
    let sharing = crate::shared_checkout::HostSharing::of(&sessions);
    let worktrees = sessions
        .core
        .as_ref()
        .map(|core| {
            core.workspaces
                .iter()
                .filter_map(|workspace| {
                    Some(WorktreeInfo {
                        host: endpoint.id.clone(),
                        workspace: workspace.id.clone(),
                        path: workspace.cwd.clone(),
                        branch: workspace.branch.clone(),
                        linked: workspace.worktree.as_ref()?.linked,
                        shared_checkout: sharing
                            .mark_of(&sessions, sheprd_session::Keeper::App, &workspace.id)
                            .map(|mark| mark.sharing.name().to_owned()),
                    })
                })
                .take(512)
                .collect()
        })
        .unwrap_or_default();
    Response::Work {
        reply: Reply::Worktrees { worktrees },
    }
}

/// The caller's workspace `dialog` may act on, refusing the request as the
/// dialog itself would: opening or deleting from a Herdr 1 workspace, which
/// Herdr's own command does, an invalid branch or base, a disabled backend,
/// or a folder outside Git. Any workspace, whoever keeps it, may create.
fn checked<'a>(
    view: &SheprdWindow,
    caller: impl Into<Source<'a>>,
    dialog: &Dialog,
) -> Result<String, Response> {
    let id = selected_workspace(view, caller)?;
    if !matches!(dialog, Dialog::Create(..)) && !view.is_kept_workspace(&id) {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "Use Herdr's worktree command for a Herdr 1 workspace",
        ));
    }
    if let Dialog::Create(Some(branch), _, _) = dialog
        && let Err(error) = crate::worktree::validate_branch(branch)
    {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            error.to_string(),
        ));
    }
    if let Dialog::Create(_, _, Some(base)) = dialog
        && base != "HEAD"
        && let Err(error) = crate::worktree::validate_branch(base)
    {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            error.to_string(),
        ));
    }
    if let Dialog::Create(_, Some(backend), _) = dialog
        && ((*backend == sheprd_backend::WorktreeBackend::TMUX && !cfg!(feature = "tmux"))
            || (*backend == sheprd_backend::WorktreeBackend::T3 && !view.config.features.acp_chats))
    {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "This worktree backend is disabled",
        ));
    }
    let sessions = view.sessions(view.selected_endpoint);
    let tree = sessions
        .workspace(&id)
        .and_then(|workspace| workspace.worktree.as_ref());
    let delete = matches!(dialog, Dialog::Delete);
    if tree.is_none() || (delete && tree.is_none_or(|tree| !tree.linked)) {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "This operation needs a Git checkout; deletion requires a linked worktree",
        ));
    }
    Ok(id)
}

/// A creation without the dialog under way, possibly probing whether tmux is
/// available on the host first, whose caller is answered once its workspace
/// exists, or with the refusal.
#[derive(Debug)]
pub(crate) struct Creating(Option<CreateNowStep>);

#[derive(Debug)]
struct Probe {
    host: Host,
    endpoint_id: String,
    id: String,
    keeper: sheprd_session::Keeper,
    branch: Option<String>,
    base: Option<String>,
}

#[derive(Debug)]
enum CreateNowStep {
    Creating(KeptAnswer),
    Probing { rx: Receiver<bool>, probe: Probe },
}

impl Creating {
    /// Follows `answer`, which the creation's landing tells.
    #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
    pub(crate) fn new(answer: KeptAnswer) -> Self {
        Self(Some(CreateNowStep::Creating(answer)))
    }

    /// The caller's answer, once the creation ended; told once.
    #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
    pub(crate) fn answer(&self) -> Option<Response> {
        match self.0.as_ref() {
            Some(CreateNowStep::Creating(answer)) => answer.take().map(created),
            _ => None,
        }
    }

    /// [`Self::answer`] as a remote caller's reply label holds it.
    #[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
    pub(crate) fn reply(&self) -> Option<String> {
        self.answer()
            .map(|response| crate::remote_work::encode(&response))
    }

    /// Advances the creation and returns its encoded remote reply once it ends.
    pub(crate) fn poll_reply(
        &mut self,
        view: &mut SheprdWindow,
        cx: &mut Context<SheprdWindow>,
    ) -> Option<String> {
        self.poll_with(|probe, tmux_ok| finish_probe(view, probe, tmux_ok, cx))
            .map(|response| crate::remote_work::encode(&response))
    }

    fn poll_with(
        &mut self,
        start: impl FnOnce(Probe, bool) -> Result<KeptAnswer, Response>,
    ) -> Option<Response> {
        let current = self.0.take()?;
        match current {
            CreateNowStep::Creating(answer) => match answer.take() {
                Some(result) => Some(created(result)),
                None => {
                    self.0 = Some(CreateNowStep::Creating(answer));
                    None
                }
            },
            CreateNowStep::Probing { rx, probe } => match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.0 = Some(CreateNowStep::Probing { rx, probe });
                    None
                }
                Err(TryRecvError::Disconnected) => Some(Response::error(
                    ErrorCode::Failed,
                    "Could not check tmux availability on this host",
                )),
                Ok(tmux_ok) => match start(probe, tmux_ok) {
                    Ok(answer) => {
                        self.0 = Some(CreateNowStep::Creating(answer));
                        None
                    }
                    Err(response) => Some(response),
                },
            },
        }
    }
}

fn finish_probe(
    view: &mut SheprdWindow,
    probe: Probe,
    tmux_ok: bool,
    cx: &mut Context<SheprdWindow>,
) -> Result<KeptAnswer, Response> {
    view.core_terminals.record_tmux_state(&probe.host, tmux_ok);
    if view
        .endpoints
        .get(view.selected_endpoint)
        .is_none_or(|endpoint| endpoint.id != probe.endpoint_id)
    {
        return Err(not_found("The workspace's host is no longer selected"));
    }
    let backend = view.cli_worktree_backend(probe.keeper, cx);
    start_worktree_create(
        view,
        &probe.id,
        probe.branch,
        probe.base.as_deref(),
        backend,
        cx,
    )
}

fn start_worktree_create(
    view: &mut SheprdWindow,
    id: &str,
    branch: Option<String>,
    base: Option<&str>,
    backend: sheprd_backend::WorktreeBackend,
    cx: &mut Context<SheprdWindow>,
) -> Result<KeptAnswer, Response> {
    let answer = KeptAnswer::default();
    let told = answer.clone();
    let made = if backend == sheprd_backend::WorktreeBackend::HERDR {
        view.create_herdr_worktree_now(id, branch, base, told)
    } else {
        view.create_kept_worktree_now(id, branch, base, Some(backend), told, cx)
    };
    match made {
        Ok(()) => Ok(answer),
        Err(error @ crate::Error::InvalidBranchName) => Err(Response::error(
            ErrorCode::InvalidRequest,
            error.to_string(),
        )),
        Err(error) => Err(Response::error(ErrorCode::Failed, error.to_string())),
    }
}

/// Starts creating a worktree of the caller's workspace without the dialog,
/// on any backend (Herdr 1's daemon for Herdr 1, Git for the others), probing
/// tmux first when needed, or refuses as the dialog would.
pub(super) fn start_now<'a>(
    view: &mut SheprdWindow,
    caller: impl Into<Source<'a>>,
    dialog: Dialog,
    cx: &mut Context<SheprdWindow>,
) -> Result<Creating, Response> {
    let id = checked(view, caller, &dialog)?;
    let Dialog::Create(branch, backend, base) = dialog else {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Only a creation runs at once",
        ));
    };
    let keeper = view
        .sessions(view.selected_endpoint)
        .workspace(&id)
        .map_or(sheprd_session::Keeper::App, |workspace| workspace.keeper);
    if backend.is_none() && view.cli_worktree_needs_tmux_probe(keeper, cx) {
        let endpoint = &view.endpoints[view.selected_endpoint];
        let endpoint_id = endpoint.id.clone();
        let host = Host::of(&crate::browser::scope(endpoint));
        if let Some(probe) = view.probe_tmux_provider(&host) {
            let (send, rx) = sync_channel(1);
            return match std::thread::Builder::new()
                .name("worktree-tmux-probe".into())
                .spawn(move || {
                    let _ = send.send(probe());
                }) {
                Ok(_) => Ok(Creating(Some(CreateNowStep::Probing {
                    rx,
                    probe: Probe {
                        host,
                        endpoint_id,
                        id,
                        keeper,
                        branch,
                        base,
                    },
                }))),
                Err(error) => {
                    tracing::warn!(%error, "Could not start the worktree tmux probe");
                    Err(Response::error(
                        ErrorCode::Failed,
                        "Could not check tmux availability on this host",
                    ))
                }
            };
        }
        view.core_terminals.record_tmux_state(&host, false);
    }
    let backend = backend.unwrap_or_else(|| view.cli_worktree_backend(keeper, cx));
    start_worktree_create(view, &id, branch, base.as_deref(), backend, cx)
        .map(|answer| Creating(Some(CreateNowStep::Creating(answer))))
}

/// Creates a worktree of the caller's workspace at once, without the
/// dialog, on any backend: Herdr 1's daemon makes a Herdr 1 one, Git the
/// others, which the app keeps a workspace for. Answers once its workspace
/// exists, or with the refusal.
pub(super) fn create_now(
    caller: Caller,
    dialog: Dialog,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            incoming.respond(response);
            return;
        }
    };
    let mut creating = match handle.update(cx, |view, _, cx| start_now(view, &caller, dialog, cx)) {
        Ok(Ok(creating)) => creating,
        Ok(Err(response)) => {
            incoming.respond(response);
            return;
        }
        Err(_) => {
            incoming.respond(Response::error(ErrorCode::NoWindow, "The window closed"));
            return;
        }
    };
    watches.add(
        incoming,
        Duration::from_secs(CREATE_WAIT_SECONDS),
        move |cx| {
            creating.poll_with(|probe, tmux_ok| {
                match handle.update(cx, |view, _, cx| finish_probe(view, probe, tmux_ok, cx)) {
                    Ok(result) => result,
                    Err(_) => Err(Response::error(ErrorCode::NoWindow, "The window closed")),
                }
            })
        },
        Response::error(
            ErrorCode::Timeout,
            "The worktree was not made in time; Sheprd shows what happened",
        ),
        cx,
    );
}

/// How a creation without the dialog ended, for its caller.
fn created(result: Result<KeptCreated, KeptNotMade>) -> Response {
    match result {
        Ok(created) => Response::Work {
            reply: Reply::Worktrees {
                worktrees: vec![WorktreeInfo {
                    host: created.host,
                    workspace: created.workspace,
                    path: created.path,
                    branch: Some(created.branch),
                    linked: true,
                    shared_checkout: None,
                }],
            },
        },
        Err(KeptNotMade::Refused(message)) => Response::error(ErrorCode::Failed, message),
        Err(KeptNotMade::Unkept { path }) => Response::error(
            ErrorCode::Failed,
            format!("Made {path}, but could not keep a workspace for it"),
        ),
    }
}

pub(super) fn dialog<'a>(
    view: &mut SheprdWindow,
    caller: impl Into<Source<'a>>,
    dialog: Dialog,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    let id = match checked(view, caller, &dialog) {
        Ok(id) => id,
        Err(error) => return error,
    };
    let delete = matches!(dialog, Dialog::Delete);
    let action = if delete {
        WorkspaceAction::DeleteWorktree
    } else {
        WorkspaceAction::NewWorktree
    };
    view.open_workspace_dialog_for(&id, action, Point::default(), window, cx);
    if view.menu.page != Some(Page::Dialog(action)) {
        view.dismiss_menu(window, cx);
        return Response::error(ErrorCode::Failed, "The worktree dialog did not open");
    }
    match dialog {
        Dialog::Create(branch, backend, base) => {
            if let Some(form) = &mut view.menu.worktree {
                form.backend = backend;
                if let Some(missing) = base.and_then(|base| form.base.want(base)) {
                    view.menu.error =
                        Some(crate::i18n::fl!("worktree-base-missing", branch = missing));
                }
            }
            if let (Some(input), Some(branch)) = (&mut view.menu.input, branch) {
                *input = crate::dialog_input::DialogInput::branch(branch);
            }
        }
        Dialog::Open => view.show_existing_worktrees(window, cx),
        _ => {}
    }
    bring_forward(window, cx);
    Response::done("Opened the worktree dialog; review and confirm in Sheprd")
}
