//! `chat`: list the window's chat panes, or show a chat view or its terminal.
use super::{Context, Output, unexpected};
use crate::{
    chat::pull_requests,
    cli::control::{ChatCommand, ChatPrCommand, ChatRailCommand, ChatRailRun},
    control::protocol::{
        Request, Response,
        chat::{ChatInfo, ChatOp, Reply, ResumableInfo, ShortcutInfo},
    },
};
use std::fmt::Write as _;

/// One chat pane as a line of text.
pub(super) fn describe(chat: &ChatInfo) -> String {
    let mut line = format!(
        "{}  {}  {}{}  {}",
        chat.pane_id,
        if chat.agent.is_empty() {
            "agent"
        } else {
            &chat.agent
        },
        chat.status,
        if chat.attached { "" } else { " (reconnecting)" },
        if chat.shown { "chat view" } else { "terminal" },
    );
    if let Some(model) = &chat.model {
        let _ = write!(line, "  {model}");
    }
    if let Some(context) = chat.context {
        let _ = write!(line, "  {context}% context");
    }
    if chat.permissions > 0 {
        let _ = write!(line, "  {} waiting for permission", chat.permissions);
    }
    if chat.queued > 0 {
        let _ = write!(line, "  {} queued", chat.queued);
    }
    line
}

pub(super) fn chat(command: ChatCommand, context: &Context) -> crate::Result<Output> {
    let op = match command {
        ChatCommand::Status => ChatOp::Status,
        ChatCommand::New { agent, pane, brief } => ChatOp::New {
            agent: agent.map(|agent| agent.name().to_owned()),
            pane,
            prompt: brief.map(crate::control::brief::read).transpose()?,
        },
        ChatCommand::Convert { pane } => ChatOp::Convert { pane },
        ChatCommand::Resume {
            pane,
            cwd,
            session,
            all,
        } => ChatOp::Resume {
            cwd: resume_folder(cwd, pane.is_none() && session.is_none() && !all),
            pane,
            session,
            all,
        },
        ChatCommand::View { switch, pane } => ChatOp::View { switch, pane },
        ChatCommand::Switch { agent, model, pane } => {
            if pane.is_none()
                && context.window.is_none()
                && let Some(env) = std::env::var_os(sheprd_chat_protocol::AGENT_CHAT_ENV)
                    .filter(|value| !value.is_empty())
            {
                let reply = crate::chat::switch::run(Some(env.as_os_str()), agent, model)?;
                return format_switch_reply(reply);
            }
            ChatOp::Switch {
                agent: agent.map(|agent| agent.name().to_owned()),
                model,
                pane,
            }
        }
        ChatCommand::Shortcuts => ChatOp::Shortcuts,
        ChatCommand::Favorite { switch, pane } => ChatOp::Favorite { switch, pane },
        ChatCommand::Unread { switch, pane } => ChatOp::Unread { switch, pane },
        ChatCommand::Voice { switch, pane } => ChatOp::Voice { switch, pane },
        // Answered by the caller's own chat, not the app.
        ChatCommand::PullRequests(command) => return chat_pull_requests(command),
        ChatCommand::Rail(command) => return chat_rail_panels(command, context.json),
    };
    match context.call(Request::Chat, op)? {
        Response::Chat {
            reply: Reply::Chats { chats },
        } => {
            let json = serde_json::json!({ "chats": chats });
            if chats.is_empty() {
                return Ok(Output::data("No chat panes", &json)?.nothing());
            }
            let text: Vec<String> = chats.iter().map(describe).collect();
            Output::data(text.join("\n"), &json)
        }
        Response::Chat {
            reply: Reply::View { pane_id, shown },
        } => Output::data(
            if shown {
                format!("{pane_id} shows its chat view")
            } else {
                format!("{pane_id} shows its terminal")
            },
            &serde_json::json!({ "pane_id": pane_id, "shown": shown }),
        ),
        Response::Chat {
            reply: Reply::Favorite { pane_id, favorite },
        } => Output::data(
            if favorite {
                format!("{pane_id} is a favorite")
            } else {
                format!("{pane_id} is not a favorite")
            },
            &serde_json::json!({ "pane_id": pane_id, "favorite": favorite }),
        ),
        Response::Chat {
            reply: Reply::Unread { pane_id, unread },
        } => Output::data(
            if unread {
                format!("{pane_id} is unread")
            } else {
                format!("{pane_id} is read")
            },
            &serde_json::json!({ "pane_id": pane_id, "unread": unread }),
        ),
        Response::Chat {
            reply: Reply::Voice { pane_id, on },
        } => Output::data(
            if on {
                format!("{pane_id} is in voice mode")
            } else {
                format!("{pane_id} is not in voice mode")
            },
            &serde_json::json!({ "pane_id": pane_id, "voice": on }),
        ),
        Response::Chat {
            reply: Reply::Started { agent },
        } => Output::data(
            format!("Starting a {agent} chat"),
            &serde_json::json!({ "agent": agent, "started": true }),
        ),
        Response::Chat {
            reply: Reply::Resumable { sessions },
        } => {
            let json = serde_json::json!({ "sessions": sessions });
            if sessions.is_empty() {
                return Ok(Output::data("No earlier sessions to resume", &json)?.nothing());
            }
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| {
                    i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
                });
            let text: Vec<String> = sessions
                .iter()
                .map(|row| describe_resumable(row, now))
                .collect();
            Output::data(text.join("\n"), &json)
        }
        Response::Chat {
            reply: Reply::AlreadyOpen { agent, pane_id },
        } => Output::data(
            format!("The {agent} session already runs in the chat over {pane_id}"),
            &serde_json::json!({ "agent": agent, "pane_id": pane_id, "started": false }),
        ),
        Response::Chat {
            reply: Reply::Converting { agent, pane_id },
        } => Output::data(
            format!("Moving {agent} in {pane_id} into a chat"),
            &serde_json::json!({ "agent": agent, "pane_id": pane_id, "converting": true }),
        ),
        Response::Chat {
            reply:
                Reply::Shortcuts {
                    shortcuts,
                    sort,
                    updated_ms,
                    complete,
                },
        } => {
            let json = serde_json::json!({
                "shortcuts": shortcuts,
                "sort": sort,
                "updated_ms": updated_ms,
                "complete": complete,
            });
            if shortcuts.is_empty() {
                return Ok(Output::data("No text shortcuts", &json)?.nothing());
            }
            Output::data(describe_shortcuts(&shortcuts, complete), &json)
        }
        Response::Chat {
            reply: reply @ (Reply::SwitchOptions(_) | Reply::Switched { .. }),
        } => format_switch_reply(reply),
        response => Err(unexpected(response)),
    }
}

/// The folder `chat resume` lists the project of: `cwd` made absolute, or
/// with none, this process's own when `own` (no pane or session named).
fn resume_folder(cwd: Option<String>, own: bool) -> Option<String> {
    let here = std::env::current_dir().ok();
    match cwd {
        Some(cwd) => Some(match &here {
            Some(here) if std::path::Path::new(&cwd).is_relative() => {
                here.join(&cwd).to_string_lossy().into_owned()
            }
            _ => cwd,
        }),
        None if own => here.map(|here| here.to_string_lossy().into_owned()),
        None => None,
    }
}

/// One session a line: its id, agent, branch, size, age, and title, and
/// the chat already running it. `now` is in Unix seconds.
pub(super) fn describe_resumable(row: &ResumableInfo, now: i64) -> String {
    let mut line = format!("{}  {}", row.session_id, row.agent);
    if let Some(branch) = &row.branch {
        let _ = write!(line, "  {branch}");
    }
    let _ = write!(line, "  {} messages", row.messages);
    if let Some(updated) = row.updated_ms {
        let _ = write!(
            line,
            "  {}",
            crate::ago::english(crate::ago::since(updated / 1000, now))
        );
    }
    if let Some(title) = &row.title {
        let _ = write!(line, "  {}", crate::notifications::safe_text(title, 120));
    }
    if let Some(pane) = &row.open_in {
        let _ = write!(line, "  (open in {pane})");
    }
    line
}

/// The shortcuts as text: each label, then its text indented beneath it.
pub(super) fn describe_shortcuts(shortcuts: &[ShortcutInfo], complete: bool) -> String {
    let mut text = String::new();
    for shortcut in shortcuts {
        let _ = writeln!(text, "{}", shortcut.label);
        for line in shortcut.text.lines() {
            let _ = writeln!(text, "    {line}");
        }
    }
    if !complete {
        text.push_str("(more shortcuts than one answer holds)\n");
    }
    text.trim_end().to_owned()
}

/// Formats a `SwitchOptions` or `Switched` reply for both direct chat-socket
/// and control-server callers.
fn format_switch_reply(reply: Reply) -> crate::Result<Output> {
    match reply {
        Reply::SwitchOptions(info) => {
            let crate::control::protocol::chat::SwitchOptionsInfo {
                pane_id,
                agent,
                current_agent,
                model,
                model_id,
                available_agents,
                models,
            } = *info;
            let mut text = String::new();
            match &current_agent {
                Some(name) => {
                    let _ = writeln!(text, "Agent: {agent} ({name})");
                }
                None => {
                    let _ = writeln!(text, "Agent: {agent}");
                }
            }
            if let Some(model_name) = &model {
                match &model_id {
                    Some(id) if id != model_name => {
                        let _ = writeln!(text, "Model: {model_name} ({id})");
                    }
                    _ => {
                        let _ = writeln!(text, "Model: {model_name}");
                    }
                }
            }
            if available_agents.is_empty() {
                let _ = writeln!(text, "Available agents: (fixed)");
            } else {
                let names: Vec<&str> = available_agents
                    .iter()
                    .map(|info| info.name.as_str())
                    .collect();
                let _ = writeln!(text, "Available agents: {}", names.join(", "));
            }
            if !models.is_empty() {
                let _ = writeln!(text, "Models:");
                for choice in &models {
                    let mark = if choice.current { "*" } else { " " };
                    let _ = write!(text, "  {mark} {}", choice.id);
                    if choice.name != choice.id {
                        let _ = write!(text, "  {}", choice.name);
                    }
                    if let Some(group) = &choice.group {
                        let _ = write!(text, "  [{group}]");
                    }
                    text.push('\n');
                }
            }
            let json = serde_json::json!({
                "pane_id": pane_id,
                "agent": agent,
                "current_agent": current_agent,
                "model": model,
                "model_id": model_id,
                "available_agents": available_agents,
                "models": models,
            });
            Output::data(text.trim_end().to_owned(), &json)
        }
        Reply::Switched {
            pane_id,
            agent,
            model,
            scheduled,
        } => {
            let target = match &model {
                Some(model) => format!("{agent} ({model})"),
                None => agent.clone(),
            };
            let line = if scheduled {
                format!("Scheduled switch of {pane_id} to {target} when the current turn finishes")
            } else {
                format!("Switched {pane_id} to {target}")
            };
            Output::data(
                line,
                &serde_json::json!({
                    "pane_id": pane_id,
                    "agent": agent,
                    "model": model,
                    "scheduled": scheduled,
                }),
            )
        }
        other => Err(unexpected(Response::Chat { reply: other })),
    }
}

/// `chat pr`, against the chat the caller is the agent of.
fn chat_pull_requests(command: ChatPrCommand) -> crate::Result<Output> {
    let env = std::env::var_os(sheprd_chat_protocol::AGENT_CHAT_ENV);
    let chat = pull_requests::address(env.as_deref())?;
    match command {
        ChatPrCommand::List => {
            let pulls = pull_requests::list(&chat)?;
            let json = serde_json::json!({ "pull_requests": pulls });
            if pulls.is_empty() {
                return Ok(Output::data("No pull requests in this chat", &json)?.nothing());
            }
            Output::data(describe_pull_requests(&pulls), &json)
        }
        ChatPrCommand::Add { url } => {
            let pull = pull_requests::add(&chat, &url)?;
            Output::data(
                format!("{} shows in this chat's rail", pull.url),
                &serde_json::json!({ "added": true, "pull_request": pull }),
            )
        }
    }
}

/// `chat rail run`: the command's own output is already printed, so this
/// adds only what went wrong around it.
fn chat_rail_run(run: &ChatRailRun, json: bool) -> crate::Result<Output> {
    let env = std::env::var_os(sheprd_chat_protocol::AGENT_CHAT_ENV);
    let report = crate::chat::rail_run::run(run, env.as_deref(), json);
    let mut notes = String::new();
    if let Some(error) = &report.error {
        let _ = writeln!(notes, "sheprd: cannot run the command: {error}");
    }
    if let Some(error) = &report.hidden {
        let _ = writeln!(notes, "sheprd: not shown in the right sidebar: {error}");
    }
    Ok(Output::data("", &report.json())?
        .with_stderr(notes)
        .exiting(report.status))
}

/// `chat rail`, against the caller's chat (`SHEPRD_CHAT_ENDPOINT`) or its
/// worktree (`--worktree` / `--cwd`).
fn chat_rail_panels(command: ChatRailCommand, json: bool) -> crate::Result<Output> {
    use std::{io::Read, path::PathBuf};
    let env = std::env::var_os(sheprd_chat_protocol::AGENT_CHAT_ENV);
    let resolve_cwd = |cwd: Option<String>| -> crate::Result<PathBuf> {
        match cwd {
            Some(path) => Ok(PathBuf::from(path)),
            None => Ok(std::env::current_dir()?),
        }
    };
    match command {
        ChatRailCommand::Run(run) => chat_rail_run(&run, json),
        ChatRailCommand::List { worktree, cwd } => {
            if worktree {
                let panels = if cwd.is_none()
                    && let Ok(chat) = pull_requests::address(env.as_deref())
                {
                    crate::chat::rail_cli::list_worktree_over_chat(&chat)?
                } else {
                    let dir = resolve_cwd(cwd)?;
                    crate::chat::rail_cli::list_worktree_dir(&dir)?
                };
                let json = serde_json::json!({ "scope": "worktree", "panels": panels });
                if panels.is_empty() {
                    return Ok(
                        Output::data("No worktree rail panels for this checkout", &json)?.nothing(),
                    );
                }
                let lines = panels
                    .iter()
                    .map(|entry| format!("{}  {}", entry.panel.id, entry.panel.title))
                    .collect::<Vec<_>>()
                    .join("\n");
                return Output::data(lines, &json);
            }
            let chat = pull_requests::address(env.as_deref())?;
            let panels = crate::chat::rail_cli::list(&chat)?;
            let json = serde_json::json!({ "panels": panels });
            if panels.is_empty() {
                return Ok(Output::data("No agent rail panels in this chat", &json)?.nothing());
            }
            let lines = panels
                .iter()
                .map(|panel| format!("{}  {}", panel.id, panel.title))
                .collect::<Vec<_>>()
                .join("\n");
            Output::data(lines, &json)
        }
        ChatRailCommand::Upsert {
            source,
            worktree,
            cwd,
        } => {
            let raw = if source == "-" {
                let mut buf = String::new();
                std::io::stdin()
                    .take((sheprd_chat_protocol::rail::MAX_PANEL_BYTES + 1) as u64)
                    .read_to_string(&mut buf)?;
                buf
            } else if let Some(path) = source.strip_prefix('@') {
                std::fs::read_to_string(path)?
            } else {
                source
            };
            let panel: sheprd_chat_protocol::RailPanel =
                serde_json::from_str(&raw).map_err(|_| {
                    pull_requests::Error::Rejected(
                        sheprd_chat_protocol::Rejection::InvalidRailPanel,
                    )
                })?;
            if worktree {
                let entry = if cwd.is_none()
                    && let Ok(chat) = pull_requests::address(env.as_deref())
                {
                    crate::chat::rail_cli::upsert_worktree_over_chat(&chat, panel)?
                } else {
                    let dir = resolve_cwd(cwd)?;
                    crate::chat::rail_cli::upsert_worktree_dir(&dir, panel)?
                };
                return Output::data(
                    format!(
                        "{} shows in this worktree's right sidebar",
                        entry.panel.title
                    ),
                    &serde_json::json!({ "upserted": true, "scope": "worktree", "panel": entry }),
                );
            }
            let chat = pull_requests::address(env.as_deref())?;
            let panel = crate::chat::rail_cli::upsert(&chat, panel)?;
            Output::data(
                format!("{} shows in this chat's right sidebar", panel.title),
                &serde_json::json!({ "upserted": true, "panel": panel }),
            )
        }
        ChatRailCommand::Remove { id, worktree, cwd } => {
            if worktree {
                if cwd.is_none()
                    && let Ok(chat) = pull_requests::address(env.as_deref())
                {
                    crate::chat::rail_cli::remove_worktree_over_chat(&chat, &id)?;
                } else {
                    let dir = resolve_cwd(cwd)?;
                    crate::chat::rail_cli::remove_worktree_dir(&dir, &id)?;
                }
                return Output::data(
                    format!("Removed worktree rail panel `{id}`"),
                    &serde_json::json!({ "removed": true, "scope": "worktree", "id": id }),
                );
            }
            let chat = pull_requests::address(env.as_deref())?;
            crate::chat::rail_cli::remove(&chat, &id)?;
            Output::data(
                format!("Removed rail panel `{id}`"),
                &serde_json::json!({ "removed": true, "id": id }),
            )
        }
    }
}

/// One pull request a line: its number, repository, address, and what the
/// agent did to it.
pub(super) fn describe_pull_requests(pulls: &[sheprd_chat_protocol::PullRequest]) -> String {
    let lines: Vec<String> = pulls
        .iter()
        .map(|pull| {
            let mut line = format!("#{}  {}  {}", pull.number, pull.repo, pull.url);
            if !pull.actions.is_empty() {
                let actions: Vec<String> = pull
                    .actions
                    .iter()
                    .filter_map(|action| serde_json::to_value(action).ok())
                    .filter_map(|value| value.as_str().map(str::to_owned))
                    .collect();
                let _ = write!(line, "  {}", actions.join(", "));
            }
            line
        })
        .collect();
    lines.join("\n")
}
