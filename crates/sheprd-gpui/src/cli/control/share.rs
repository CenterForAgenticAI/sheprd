//! `sheprd share catalog` and `sheprd share dispatch`.
use super::{Args, CliError, unknown};
use crate::{
    cli::args::utf8,
    control::protocol::share::{
        DispatchRequest, DispatchTarget, ExistingWorktreeTarget, MAX_SHARE_ATTACHMENTS,
        NewWorktreeTarget,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareCommand {
    /// Lists hosts, projects, installed ACP agents/models, and open chats.
    Catalog,
    /// Creates a new worktree + ACP chat (or prompts an existing chat) with
    /// optional screenshot attachments and a prompt.
    Dispatch(Box<DispatchRequest>),
}

pub(super) fn share(args: &mut Args) -> Result<ShareCommand, CliError> {
    match args.verb() {
        None => {
            args.finish()?;
            Ok(ShareCommand::Catalog)
        }
        Some(verb) if verb == "catalog" => {
            args.finish()?;
            Ok(ShareCommand::Catalog)
        }
        Some(verb) if verb == "dispatch" => dispatch(args),
        Some(verb) => Err(unknown("share", verb)),
    }
}

fn dispatch(args: &mut Args) -> Result<ShareCommand, CliError> {
    let host_id = args
        .text_option("--host")?
        .unwrap_or_else(|| crate::endpoint::LOCAL.to_owned());
    let pane_id = args.text_option("--pane")?;
    let workspace_id = args.text_option("--workspace")?;
    let project_path = args.text_option("--project")?;
    let branch = args.text_option("--branch")?.unwrap_or_default();
    let title = args.text_option("--title")?;
    let agent = args
        .text_option("--agent")?
        .unwrap_or_else(|| "claude".to_owned());
    let model = args.text_option("--model")?;
    let model_option = args.text_option("--model-option")?;
    let thought_level = args.text_option("--thought")?;
    let thought_option = args.text_option("--thought-option")?;
    let mode = args.text_option("--mode")?;
    let mode_option = args.text_option("--mode-option")?;
    let auto_accept = args.flag("--auto-accept");
    let no_focus = args.flag("--no-focus");
    let prompt_opt = args.text_option("--prompt")?;
    let raw_attachments = args.options("--image")?;
    if raw_attachments.len() > MAX_SHARE_ATTACHMENTS {
        return Err(CliError::InvalidValue("--image: at most 4 images"));
    }
    let mut attachments = Vec::with_capacity(raw_attachments.len());
    for raw in raw_attachments {
        let abs = std::path::absolute(&raw)
            .map_err(|_| CliError::InvalidValue("--image: invalid path"))?;
        attachments.push(utf8(abs.into_os_string())?);
    }
    let positional = args.words()?;
    let prompt = match (prompt_opt, positional) {
        (Some(_), Some(_)) => return Err(CliError::Conflicting("--prompt", "PROMPT")),
        (Some(p), None) | (None, Some(p)) => p,
        (None, None) => String::new(),
    };
    if prompt.trim().is_empty() && attachments.is_empty() {
        return Err(CliError::MissingArgument {
            command: "share dispatch",
            what: "--prompt TEXT or --image PATH",
        });
    }
    let target = match (pane_id, workspace_id, project_path) {
        (Some(_), Some(_), _) => return Err(CliError::Conflicting("--pane", "--workspace")),
        (Some(_), None, Some(_)) => return Err(CliError::Conflicting("--pane", "--project")),
        (None, Some(_), Some(_)) => return Err(CliError::Conflicting("--workspace", "--project")),
        (Some(pane_id), None, None) => DispatchTarget::ExistingChat { host_id, pane_id },
        (None, Some(workspace_id), None) => {
            DispatchTarget::ExistingWorktree(Box::new(ExistingWorktreeTarget {
                host_id,
                workspace_id,
                agent,
                model,
                model_option,
                thought_level,
                thought_option,
                mode,
                mode_option,
                auto_accept,
            }))
        }
        (None, None, Some(project_path)) => {
            let project_path = if host_id == crate::endpoint::LOCAL {
                let abs = std::path::absolute(&project_path)
                    .map_err(|_| CliError::InvalidValue("--project: invalid path"))?;
                utf8(abs.into_os_string())?
            } else {
                project_path
            };
            DispatchTarget::NewWorktree(Box::new(NewWorktreeTarget {
                host_id,
                project_path,
                branch,
                title,
                agent,
                model,
                model_option,
                thought_level,
                thought_option,
                mode,
                mode_option,
                auto_accept,
            }))
        }
        (None, None, None) => {
            return Err(CliError::MissingArgument {
                command: "share dispatch",
                what: "--project PATH, --workspace ID, or --pane ID",
            });
        }
    };
    Ok(ShareCommand::Dispatch(Box::new(DispatchRequest {
        target,
        prompt,
        attachments,
        focus: !no_focus,
    })))
}
