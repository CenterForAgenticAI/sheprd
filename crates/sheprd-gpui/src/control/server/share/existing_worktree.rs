//! Dispatches a share request into an already-open workspace / worktree by
//! uploading any screenshots to remote hosts, starting a new ACP chat tab with
//! the requested settings, waiting until the chat is idle, and sending the
//! initial prompt + attachments.

use super::{
    DispatchSink, UploadResult, drive_async_dispatch, not_found, try_deliver_to_new_chat,
    with_window,
};
use crate::control::{
    protocol::{Caller, ErrorCode, Response, share::Reply},
    server::{Watches, work::bring_forward},
};
use gpui::App;
use sheprd_chat_protocol::{Agent, Attachment, EndpointId, Settings};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

pub(super) struct ExistingWorktreeJob {
    pub(super) caller: Caller,
    pub(super) host_id: String,
    pub(super) workspace_id: String,
    pub(super) agent: Agent,
    pub(super) carry: Settings,
    pub(super) prompt: String,
    pub(super) attachments: Vec<PathBuf>,
    pub(super) focus: bool,
}

enum Stage {
    WaitingUpload {
        upload_result: UploadResult,
    },
    WaitingChat {
        workspace_label: String,
        endpoint_id: EndpointId,
        attachments: Vec<Attachment>,
    },
}

pub(super) fn dispatch(
    job: ExistingWorktreeJob,
    sink: DispatchSink,
    watches: &mut Watches,
    cx: &mut App,
) {
    let target_lookup = with_window(&job.caller, cx, |view, _, _| {
        let Some(endpoint_index) = view
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == job.host_id)
        else {
            return Err(not_found(format!("Host {} is not configured", job.host_id)));
        };
        let exists = view
            .sessions(endpoint_index)
            .workspaces()
            .any(|ws| ws.id == job.workspace_id);
        if !exists {
            return Err(not_found(format!(
                "Workspace {} is no longer open",
                job.workspace_id
            )));
        }
        Ok(view.endpoints[endpoint_index].connection.target.clone())
    });
    let target = match target_lookup {
        Ok(target) => target,
        Err(response) => {
            sink.finish(response, cx);
            return;
        }
    };

    let mut stage = if !target.is_remote() || job.attachments.is_empty() {
        let resolved: Vec<Attachment> = job
            .attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        match start_chat(&job, &target, cx) {
            Ok((workspace_label, endpoint_id)) => Stage::WaitingChat {
                workspace_label,
                endpoint_id,
                attachments: resolved,
            },
            Err(response) => {
                sink.finish(response, cx);
                return;
            }
        }
    } else {
        let upload_result: UploadResult = Arc::new(Mutex::new(None));
        let done = upload_result.clone();
        let bg_target = target.clone();
        let attachments = job.attachments.clone();
        cx.background_executor()
            .spawn(async move {
                let uploaded = crate::core_terminals::files::upload(
                    &bg_target,
                    &attachments,
                    &AtomicBool::new(false),
                    |_, _| {},
                )
                .map_err(|error| error.to_string());
                *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(uploaded);
            })
            .detach();
        Stage::WaitingUpload { upload_result }
    };

    let step = move |cx: &mut App| -> Option<Response> {
        match &mut stage {
            Stage::WaitingUpload { upload_result } => {
                let outcome = upload_result
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()?;
                let resolved: Vec<Attachment> = match outcome {
                    Ok(remote_paths) => remote_paths
                        .into_iter()
                        .map(|path| Attachment { path })
                        .collect(),
                    Err(error) => return Some(Response::error(ErrorCode::Failed, error)),
                };
                match start_chat(&job, &target, cx) {
                    Ok((workspace_label, endpoint_id)) => {
                        stage = Stage::WaitingChat {
                            workspace_label,
                            endpoint_id,
                            attachments: resolved,
                        };
                        None
                    }
                    Err(response) => Some(response),
                }
            }
            Stage::WaitingChat {
                workspace_label,
                endpoint_id,
                attachments,
            } => {
                let agent_name = job.agent.display_name().to_owned();
                match try_deliver_to_new_chat(
                    &job.caller,
                    endpoint_id,
                    &agent_name,
                    job.prompt.clone(),
                    attachments.clone(),
                    job.focus,
                    cx,
                ) {
                    Ok(Some(pane_id)) => Some(Response::Share {
                        reply: Reply::Dispatched {
                            host_id: job.host_id.clone(),
                            workspace: Some(job.workspace_id.clone()),
                            pane_id: Some(pane_id),
                            message: format!("Started {agent_name} in {workspace_label}"),
                        },
                    }),
                    Ok(None) => None,
                    Err(response) => Some(response),
                }
            }
        }
    };

    drive_async_dispatch(
        sink,
        step,
        "The agent chat in the worktree did not come up in time",
        watches,
        cx,
    );
}

fn start_chat(
    job: &ExistingWorktreeJob,
    target: &sheprd_client::ConnectTarget,
    cx: &mut App,
) -> Result<(String, EndpointId), Response> {
    let started = with_window(&job.caller, cx, |view, window, cx| {
        if job.focus {
            let _ = view.select_worktree_host(&job.host_id, target, cx);
            bring_forward(window, cx);
        }
        view.start_chat_in_existing_workspace_with_settings(
            &job.host_id,
            target,
            &job.workspace_id,
            job.agent,
            Some(&job.carry),
            job.focus,
            cx,
        )
        .map_err(|error| Response::error(ErrorCode::Failed, error.to_string()))
    })?;
    started.ok_or_else(|| not_found(format!("Workspace {} is no longer open", job.workspace_id)))
}
