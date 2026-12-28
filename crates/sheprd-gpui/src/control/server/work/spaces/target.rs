//! Which host, folder and backend a new space gets.
use super::*;

/// Target host and default folder captured when `space create` begins, so a
/// host switch or edit while the host is probed cannot redirect creation to
/// another computer.
pub(super) struct CapturedTarget {
    pub(super) endpoint_id: String,
    /// What the host was: one edited to point elsewhere is another computer.
    connection: Box<sheprd_client::ConnectTarget>,
    pub(super) caller_ws: Option<(Keeper, String)>,
    pub(super) default_cwd: Option<String>,
}

impl CapturedTarget {
    /// Where the host is in the window now, unless it was removed or pointed
    /// elsewhere.
    fn index(&self, view: &SheprdWindow) -> Option<usize> {
        view.endpoints.iter().position(|endpoint| {
            endpoint.id == self.endpoint_id && endpoint.connection.target == *self.connection
        })
    }
}

/// The host and default folder of a new space: the caller's own host and
/// workspace folder, else the window's selected host and front workspace.
/// A named `host` other than the caller's takes the space there instead,
/// starting in `--cwd` or the host's default folder.
pub(super) fn capture_target(
    view: &SheprdWindow,
    caller: &Caller,
    host: Option<&str>,
) -> Result<(usize, CapturedTarget), Response> {
    if let Some(host) = host {
        let index = super::super::host_index(view, host)?;
        let own = find(view, caller).is_ok_and(|found| found.index == index);
        if !own {
            return Ok((
                index,
                CapturedTarget {
                    endpoint_id: view.endpoints[index].id.clone(),
                    connection: Box::new(view.endpoints[index].connection.target.clone()),
                    caller_ws: None,
                    default_cwd: None,
                },
            ));
        }
    }
    let caller_addressed = caller.workspace_id.is_some()
        || caller.terminal_id.is_some()
        || caller.pane_id.is_some()
        || caller.daemon_socket.is_some();
    if caller_addressed {
        let found = find(view, caller)?;
        let keeper = if found.herdr.is_some() {
            Keeper::Herdr1
        } else {
            Keeper::App
        };
        let default_cwd = (!found.workspace.cwd.is_empty()).then_some(found.workspace.cwd);
        let endpoint_id = view.endpoints[found.index].id.clone();
        Ok((
            found.index,
            CapturedTarget {
                endpoint_id,
                connection: Box::new(view.endpoints[found.index].connection.target.clone()),
                caller_ws: Some((keeper, found.workspace.id)),
                default_cwd,
            },
        ))
    } else {
        let Some(endpoint) = view.endpoints.get(view.selected_endpoint) else {
            return Err(not_found("The window has no host"));
        };
        let default_cwd = view
            .front_workspace_cwd()
            .map(|path| path.to_string_lossy().into_owned());
        Ok((
            view.selected_endpoint,
            CapturedTarget {
                endpoint_id: endpoint.id.clone(),
                connection: Box::new(endpoint.connection.target.clone()),
                caller_ws: None,
                default_cwd,
            },
        ))
    }
}

pub(super) fn prepare_or_probe(
    view: &mut SheprdWindow,
    caller: &Caller,
    args: &CreateArgs,
    cx: &App,
) -> Result<PrepareResult, Response> {
    let (index, target) = capture_target(view, caller, args.host.as_deref())?;
    let caller_ref = target
        .caller_ws
        .as_ref()
        .map(|(keeper, id)| (*keeper, id.as_str()));
    if view.space_needs_tmux_probe(index, args.backend, caller_ref, cx) {
        let endpoint = &view.endpoints[index];
        let check_local_dir = (!endpoint.connection.target.is_remote())
            .then(|| args.cwd.clone())
            .flatten();
        let host = Host::of(&crate::browser::scope(endpoint));
        if let Some(probe) = view.probe_tmux_provider(&host) {
            return Ok(PrepareResult::NeedTmuxProbe {
                host,
                target,
                probe,
                check_local_dir,
            });
        }
        view.core_terminals.record_tmux_state(&host, false);
    }
    if awaits_core(view, &target, args, cx) {
        return Ok(PrepareResult::AwaitCore(target));
    }
    let (plan, check_local_dir) = prepare_for_target(view, target, args.clone(), cx)?;
    Ok(PrepareResult::Ready {
        plan,
        check_local_dir,
    })
}

/// Whether the space would go to Herdr 2 unasked while its host is still
/// being asked whether it has herdr-core.
fn awaits_core(
    view: &mut SheprdWindow,
    target: &CapturedTarget,
    args: &CreateArgs,
    cx: &App,
) -> bool {
    let caller = (target.caller_ws.as_ref()).map(|(keeper, id)| (*keeper, id.as_str()));
    let Some(index) = target.index(view) else {
        return false;
    };
    args.backend.is_none()
        && view.space_backend_for(index, None, caller, cx) == Some(TerminalBackend::Core)
        && view.awaits_core_check(index, cx)
}

/// Creates the space on `target`, once its host's herdr-core is known.
pub(super) fn create_on_target(
    view: &mut SheprdWindow,
    target: CapturedTarget,
    args: CreateArgs,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> CreateStep {
    if awaits_core(view, &target, &args, cx) {
        return CreateStep::AwaitingCore(target, args);
    }
    match prepare_for_target(view, target, args, cx) {
        Ok((plan, _)) => start_create(view, plan, window, cx),
        Err(response) => CreateStep::Done(response),
    }
}

pub(super) fn prepare_for_target(
    view: &SheprdWindow,
    target: CapturedTarget,
    args: CreateArgs,
    cx: &App,
) -> Result<(Plan, Option<String>), Response> {
    let Some(index) = target.index(view) else {
        return Err(not_found("The host was removed or changed"));
    };
    let caller_ref = target
        .caller_ws
        .as_ref()
        .map(|(keeper, id)| (*keeper, id.as_str()));
    let backend = match view.space_backend_for(index, args.backend, caller_ref, cx) {
        Some(backend) => backend,
        None => return Err(unavailable_error(view, index, args.backend)),
    };
    let endpoint = &view.endpoints[index];
    let check_local_dir = (!endpoint.connection.target.is_remote())
        .then(|| args.cwd.clone())
        .flatten();
    let plan = Plan {
        endpoint_id: target.endpoint_id,
        backend,
        explicit: args.backend.is_some(),
        cwd: args.cwd.or(target.default_cwd),
        label: args.label,
        focus: args.focus,
    };
    Ok((plan, check_local_dir))
}

#[cfg(all(test, feature = "tmux"))]
pub(super) fn prepare(
    view: &SheprdWindow,
    caller: &Caller,
    args: CreateArgs,
    cx: &App,
) -> Result<(Plan, Option<String>), Response> {
    let (_, target) = capture_target(view, caller, args.host.as_deref())?;
    prepare_for_target(view, target, args, cx)
}

fn unavailable_error(
    view: &SheprdWindow,
    index: usize,
    requested: Option<TerminalBackend>,
) -> Response {
    match requested {
        Some(TerminalBackend::Tmux) if !cfg!(feature = "tmux") => Response::error(
            ErrorCode::Unsupported,
            "This build does not include tmux support",
        ),
        Some(TerminalBackend::Tmux) => {
            Response::error(ErrorCode::Unsupported, "tmux is not available on this host")
        }
        Some(TerminalBackend::Core) => Response::error(
            ErrorCode::Unsupported,
            "Herdr 2 (herdr-core) is not available on this host",
        ),
        Some(TerminalBackend::Sheprd) => Response::error(
            ErrorCode::Unsupported,
            "Sheprd daemon is not available on this host",
        ),
        Some(TerminalBackend::Herdr) => {
            if view.live_at(index).herdr_1_unavailable() {
                Response::error(
                    ErrorCode::Unsupported,
                    "Herdr 1 is not available on this host",
                )
            } else {
                Response::error(ErrorCode::Busy, "Herdr 1 is not connected on this host")
            }
        }
        None => Response::error(
            ErrorCode::Failed,
            "No terminal backend (Herdr 1, Herdr 2, tmux, or Sheprd) is available on this host",
        ),
    }
}
