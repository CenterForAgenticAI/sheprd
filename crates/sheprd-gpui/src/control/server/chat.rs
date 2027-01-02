//! `chat status`, `chat shortcuts`, `chat favorite`, `chat show`, `chat hide`,
//! and `chat toggle`.
use super::{MainWindow, Watches, in_window, not_found, socket, window_for, work::spaces};
use crate::chat::brief::Brief;
use crate::control::protocol::{
    Call, Caller, ErrorCode, Response,
    chat::{ChatOp, LinkInfo, MAX_BRIEF, Reply, valid_brief},
};
use crate::finish_alerts::{self, FinishAlerts};
use gpui::App;
use sheprd_chat_protocol::Settings;
use std::time::Duration;

fn target_pane(
    caller: &Caller,
    pane: Option<String>,
    view: &crate::SheprdWindow,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<crate::SheprdWindow>,
) -> Option<String> {
    pane.or_else(|| callers_pane(caller))
        .or_else(|| view.focused_core_chat_key(window, cx))
        .or_else(|| {
            view.live
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.focused_pane_id.clone())
        })
}

pub(super) fn serve(call: Call<ChatOp>, cx: &mut App) -> Response {
    let Call { caller, op } = call;
    match op {
        ChatOp::Inbox {
            pane, action: None, ..
        } => inbox::read(&caller, pane, cx),
        ChatOp::Inbox { .. } => Response::error(
            ErrorCode::InvalidRequest,
            "Inbox edits must wait for acknowledgement",
        ),
        ChatOp::Status => in_window(&caller, cx, |view, _, _| Response::Chat {
            reply: Reply::Chats {
                chats: info::infos(view),
            },
        }),
        ChatOp::New {
            agent,
            pane,
            model,
            prompt: None,
            no_push: false,
        } => {
            let asked = Asked { agent, model };
            start_new(&caller, asked, Destination::Tab(pane), None, cx).answer(cx)
        }
        ChatOp::New {
            prompt: None,
            no_push: true,
            ..
        } => Response::error(ErrorCode::InvalidRequest, "A muted launch requires a brief"),
        ChatOp::NewSpace { .. } => Response::error(
            ErrorCode::Failed,
            "A new space is answered once its chat tab opens",
        ),
        // Parked by `serve_parked` until its file is written.
        ChatOp::New {
            prompt: Some(_), ..
        } => Response::error(
            ErrorCode::Failed,
            "A brief is answered once its file is written",
        ),
        // Parked by `serve_parked` while reading the saved conversation or project.
        ChatOp::Fork { .. } | ChatOp::Resume { .. } => Response::error(
            ErrorCode::Failed,
            "The parked server handles conversation launches",
        ),
        // Parked by `serve_parked` until the agent has moved or stayed.
        ChatOp::Convert { .. } => {
            Response::error(ErrorCode::Failed, "A move is answered by the parked server")
        }
        ChatOp::Role { pane, role } => roles::serve(&caller, pane, role, cx),
        ChatOp::Link { pane, thread } => in_window(&caller, cx, |view, window, cx| {
            let chat = match (pane, thread) {
                (Some(_), Some(_)) => {
                    return Response::error(
                        ErrorCode::InvalidRequest,
                        "Choose either --pane or --thread",
                    );
                }
                (None, Some(thread)) => {
                    let Ok(id) = thread.parse() else {
                        return Response::error(ErrorCode::InvalidRequest, "Invalid thread ID");
                    };
                    view.chats.by_thread(id)
                }
                (pane, None) => {
                    let key = pane
                        .or_else(|| callers_pane(&caller))
                        .or_else(|| view.focused_link_pane(window, cx));
                    let Some(key) = key else {
                        return not_found("No chat pane");
                    };
                    let index = if caller.workspace_id.is_some() || caller.daemon_socket.is_some() {
                        let target = super::target(&caller);
                        let Some((index, _)) = target
                            .strictness()
                            .iter()
                            .find_map(|&strict| view.control_target(&target, strict))
                        else {
                            return not_found("The caller’s session is unavailable");
                        };
                        index
                    } else {
                        view.selected_endpoint
                    };
                    view.chat_for_link(&key, index)
                }
            };
            let Some(chat) = chat else {
                return not_found("No unique loaded ACP chat matches");
            };
            let Some((host, reference)) = view.chat_reference(chat) else {
                return not_found("The ACP conversation is unavailable or still loading");
            };
            let transcript = chat.session.transcript();
            Response::Chat {
                reply: Reply::Link(Box::new(LinkInfo {
                    reference,
                    host,
                    pane_id: chat.target.pane_id.clone(),
                    thread_id: transcript.thread.as_ref().map(|t| t.id.to_string()),
                    session_id: transcript.session.as_ref().map(|s| s.id.clone()),
                })),
            }
        }),
        ChatOp::Commands { pane } => in_window(&caller, cx, |view, window, cx| {
            let Some(pane_id) = target_pane(&caller, pane, view, window, cx) else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(chat) = view.chats.pane(&pane_id).filter(|chat| chat.available()) else {
                return not_found(format!("Pane {pane_id} has no available chat"));
            };
            let (commands, complete) = crate::control::protocol::chat::bounded_choices(
                chat.session.transcript().commands.iter().cloned(),
            );
            Response::Chat {
                reply: Reply::Commands {
                    pane_id,
                    commands,
                    complete,
                },
            }
        }),
        ChatOp::Suggestions { pane } => in_window(&caller, cx, |view, window, cx| {
            let Some(pane_id) = target_pane(&caller, pane, view, window, cx) else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(chat) = view.chats.pane(&pane_id).filter(|chat| chat.available()) else {
                return not_found(format!("Pane {pane_id} has no available chat"));
            };
            let shortcuts = crate::text_shortcuts::Store::current(cx);
            let transcript = chat.session.transcript();
            let suggestions = crate::chat::next_steps::with_history(
                transcript,
                &shortcuts,
                &view.chat_recommendations(chat, cx),
            )
            .into_iter()
            .map(|row| crate::control::protocol::chat::SuggestionInfo {
                run: row.chip.runs(transcript),
                label: row.chip.label,
                shortcut: row.chip.shortcut,
                sent: row.sent,
            })
            .collect();
            Response::Chat {
                reply: Reply::Suggestions {
                    pane_id,
                    suggestions,
                },
            }
        }),
        ChatOp::Shortcuts => in_window(&caller, cx, |_, _, cx| {
            let list = crate::text_shortcuts::Store::current(cx);
            let (shortcuts, complete) =
                crate::control::protocol::chat::bounded_shortcuts(list.visible().map(|shortcut| {
                    crate::control::protocol::chat::ShortcutInfo {
                        id: shortcut.id.clone(),
                        label: shortcut.label(),
                        title: shortcut.title.clone(),
                        text: shortcut.text.clone(),
                        uses: shortcut.uses,
                        pinned: shortcut.pinned,
                    }
                }));
            Response::Chat {
                reply: Reply::Shortcuts {
                    shortcuts,
                    sort: list.sort,
                    updated_ms: list.updated_ms,
                    complete,
                },
            }
        }),
        ChatOp::Favorite { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            // A focused herdr-core terminal counts without a chat view: it
            // is nobody's Herdr pane.
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(starred) = view.starred_pane(&pane) else {
                return not_found(format!("Pane {pane} runs no agent this window can star"));
            };
            let favorite = switch.apply(starred.favorite);
            if favorite != starred.favorite {
                crate::agent_favorites::AgentFavorites::set(
                    cx,
                    &starred.endpoint,
                    starred.key,
                    favorite,
                );
            }
            Response::Chat {
                reply: Reply::Favorite {
                    pane_id: pane,
                    favorite,
                },
            }
        }),
        ChatOp::Auto { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            let Some(pane_id) = target_pane(&caller, pane, view, window, cx) else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(chat) = view.chats.pane(&pane_id).filter(|chat| chat.available()) else {
                return not_found(format!("Pane {pane_id} has no available chat"));
            };
            let was = chat.autopilot.enabled();
            let on = switch.apply(was);
            // A chat's own agent may turn Auto off but never on: turning it
            // off and on again would reset its step limit and stops.
            if on && callers_pane(&caller).as_deref() == Some(pane_id.as_str()) {
                return Response::error(
                    ErrorCode::Unsupported,
                    "A chat's own agent cannot turn its Auto on; the person does that",
                );
            }
            // Asking again for the state it is in changes nothing, so the
            // step count and any stop stay.
            // A script never clears the step limit or a stop, whoever it
            // claims to be.
            view.choose_chat_autopilot(&pane_id, on, was, cx);
            let status = view.chats.pane(&pane_id).and_then(|chat| {
                crate::chat::autopilot_status(&chat.autopilot.phase(), chat.autopilot.steps())
            });
            Response::Chat {
                reply: Reply::Auto {
                    pane_id,
                    on,
                    status,
                },
            }
        }),
        ChatOp::Timer {
            seconds: None,
            pane,
        } => timer::read(&caller, pane, cx),
        // Parked by `serve_parked` until the chat acknowledges it.
        ChatOp::Timer { .. } => Response::error(
            ErrorCode::Failed,
            "A time limit is answered once the chat acknowledges it",
        ),
        ChatOp::Unread { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(agent) = view.read_pane(&pane) else {
                return not_found(format!("Pane {pane} runs no agent this window can mark"));
            };
            let was = view.agent_read.contains(&agent.endpoint, &agent.key);
            let unread = switch.apply(was);
            if unread != was {
                crate::agent_read::AgentRead::set(cx, &agent, !unread);
            }
            Response::Chat {
                reply: Reply::Unread {
                    pane_id: pane,
                    unread,
                },
            }
        }),
        ChatOp::Alert { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let unwatchable = || format!("Pane {pane} runs no agent this window can watch");
            let Some(target) = view.pane_target(&pane) else {
                return not_found(unwatchable());
            };
            let waits = FinishAlerts::waits(cx, &target);
            let on = switch.apply(waits);
            // Off also dismisses one already finished.
            let asked = if on && waits {
                finish_alerts::Asked::Waits
            } else {
                view.set_finish_alert(target, on, cx)
            };
            let alert = match asked {
                finish_alerts::Asked::Waits => true,
                finish_alerts::Asked::Cancelled => false,
                finish_alerts::Asked::NotRunning => return not_found(unwatchable()),
                finish_alerts::Asked::Full => {
                    return Response::error(
                        ErrorCode::Failed,
                        "Too many alerts wait already; cancel one first",
                    );
                }
            };
            Response::Chat {
                reply: Reply::Alert {
                    pane_id: pane,
                    alert,
                },
            }
        }),
        ChatOp::View { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            // A herdr-core pane is nobody's Herdr pane: the one holding the
            // keyboard comes before Herdr's focused pane.
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_chat_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            if !view.chats.pane(&pane).is_some_and(|chat| chat.available()) {
                return not_found(format!("Pane {pane} has no chat this window can show"));
            }
            let shown = switch.apply(view.chats.shown(&pane));
            view.set_chat_raw(&pane, !shown, window, cx);
            Response::Chat {
                reply: Reply::View {
                    pane_id: pane,
                    shown,
                },
            }
        }),
        ChatOp::Switch {
            agent: None,
            model: None,
            pane,
        } => switch::list(&caller, pane, cx),
        // Parked by `serve_parked` until the chat acknowledges the command.
        ChatOp::Switch { .. } => Response::error(
            ErrorCode::Failed,
            "A switch is answered once the chat acknowledges it",
        ),
        ChatOp::Voice { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_chat_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            if !view.chats.shown(&pane) {
                return not_found(format!(
                    "Pane {pane} shows no chat voice mode can open over"
                ));
            }
            let on = switch.apply(view.chat_voice_open(&pane));
            if on && !view.open_chat_voice(&pane, window, cx) {
                return not_found(format!("The chat in {pane} takes no prompts from here"));
            }
            if !on {
                view.close_chat_voice(&pane, window, cx);
            }
            Response::Chat {
                reply: Reply::Voice { pane_id: pane, on },
            }
        }),
    }
}

#[derive(Clone)]
enum Destination {
    Tab(Option<String>),
    /// A new space with this label, on the named host or else the caller's.
    Space(String, Option<String>),
}

/// The agent and model a request names, each left out for the caller's own.
#[derive(Clone)]
struct Asked {
    agent: Option<String>,
    model: Option<String>,
}

struct Opening {
    handle: MainWindow,
    wait: spaces::KeptWait,
}

impl Opening {
    fn poll(&self, cx: &mut App) -> Option<Response> {
        let response = self
            .handle
            .update(cx, |view, window, cx| {
                spaces::poll_kept(view, &self.wait, window, cx)
            })
            .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "The window closed")))?;
        Some(match response {
            Response::Work {
                reply: crate::control::protocol::work::Reply::Space { space },
            } => Response::Chat {
                reply: Reply::Space { space },
            },
            other => other,
        })
    }
}

/// What `chat new` made of a request.
enum Started {
    Opening(Box<Opening>),
    Answered(Response),
    /// The chat runs on another host, which must first get a copy of the
    /// brief; it starts once it has one.
    Copy(Box<(Brief, sheprd_client::ConnectTarget)>),
}

impl Started {
    fn failed(error: crate::chat::StartError, brief: Option<&Brief>) -> Self {
        if let crate::chat::StartError::BriefHost(target) = &error
            && target.is_remote()
            && let Some(brief) = brief.filter(|brief| brief.copy.is_none())
        {
            return Self::Copy(Box::new((brief.clone(), target.clone())));
        }
        Self::Answered(Response::error(start_code(&error), error.to_string()))
    }

    /// The answer, for a start that cannot copy its brief anywhere: one
    /// that would need a copy is refused, and its brief deleted.
    fn answer(self, cx: &App) -> Response {
        match self {
            Self::Answered(response) => response,
            Self::Opening(_) => unreachable!("space creation always waits for the first tab"),
            Self::Copy(copy) => {
                let (brief, target) = *copy;
                discard(Some(brief), cx);
                let error = crate::chat::StartError::BriefHost(target);
                Response::error(start_code(&error), error.to_string())
            }
        }
    }
}

/// `chat new`: a tab running a chat, started with `brief` when it has one.
/// A brief that does not reach a program is deleted, except one that must
/// first be copied to the chat's host, which is handed back for that.
fn start_new(
    caller: &Caller,
    asked: Asked,
    destination: Destination,
    mut brief: Option<Brief>,
    cx: &mut App,
) -> Started {
    let named = match asked
        .agent
        .map(|agent| agent.parse::<sheprd_chat_protocol::Agent>())
    {
        None => None,
        Some(Ok(agent)) => Some(agent),
        Some(Err(_)) => {
            discard(brief, cx);
            return Started::Answered(Response::error(
                ErrorCode::InvalidRequest,
                format!(
                    "Unknown agent; known agents are {}",
                    sheprd_chat_protocol::Agent::names()
                ),
            ));
        }
    };
    let own = callers_pane(caller);
    let handle = match window_for(caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            discard(brief, cx);
            return Started::Answered(response);
        }
    };
    let kept = brief.clone();
    let result = handle.update(cx, |view, window, cx| {
        let caller_index = caller_endpoint(view, caller);
        let caller_route = caller_index.and_then(|index| view.chat_route_for(index));
        // A chat's agent asking for another chat gets one like its
        // own: the same agent, unless it names another, and then
        // the same settings too.
        let like = own
            .as_deref()
            .and_then(|own| view.like_chat_on(own, caller_route.as_ref()));
        let Some(agent) = named.or(like.as_ref().map(|(agent, _)| *agent)) else {
            return Started::Answered(Response::error(
                ErrorCode::InvalidRequest,
                format!(
                    "Name an agent ({}); only a chat's own agent may leave it out",
                    sheprd_chat_protocol::Agent::names()
                ),
            ));
        };
        // The brief is the asking chat's agent's, whatever agent it starts.
        if let Some(brief) = &mut brief {
            brief.from = like.as_ref().map(|(agent, _)| *agent);
        }
        let carry = Settings::starting(agent, like.as_ref(), asked.model.as_deref());
        let carry = carry.as_ref();
        let creator = own
            .as_deref()
            .and_then(|key| view.chats.launching_chat_on(key, caller_route.as_ref()))
            .map(|pane| pane.target.endpoint.clone());
        let beside = match destination {
            Destination::Tab(pane) => pane.or(own),
            Destination::Space(label, host) => {
                let space = match spaces::ChatSpace::plan(view, caller, label, host, cx) {
                    Ok(space) => space,
                    Err(response) => return Started::Answered(response),
                };
                view.chats.creator = creator;
                view.chats.brief = brief;
                // Prepare before saving a space. A remote brief may need a copy
                // and a retry, and neither attempt should leave a placeholder.
                let result = view
                    .prepare_core_chat(agent, &space.host, carry)
                    .map_err(|error| Started::failed(error, kept.as_ref()))
                    .and_then(|spawn| {
                        space
                            .start(view, spawn, window, cx)
                            .map_err(Started::Answered)
                    });
                view.chats.creator = None;
                view.chats.brief = None;
                let wait = match result {
                    Ok(wait) => wait,
                    Err(answer) => return answer,
                };
                view.chats.last_started = Some(agent);
                cx.notify();
                return Started::Opening(Box::new(Opening {
                    handle: handle.clone(),
                    wait,
                }));
            }
        };
        // A command outside any workspace or pane may use the core tab in the
        // active group; a caller inside a Herdr workspace stays on its host.
        let unaddressed = beside.is_none() && caller_index.is_none();
        let core = unaddressed
            .then(|| view.core_chat_group_tab(None, cx))
            .flatten();
        view.chats.creator = creator;
        view.chats.brief = brief;
        let started = if let Some(key) = beside
            .as_deref()
            .filter(|key| key.starts_with("core:") || key.starts_with("core@"))
        {
            view.start_core_chat_beside(agent, key, carry, cx)
        } else {
            match core {
                Some(tab) => view.start_core_chat(agent, tab, carry, cx),
                None if unaddressed && view.kept_in_front().is_some() => {
                    view.start_kept_core_chat(agent, carry, None, false, cx)
                }
                None => {
                    let target_index = caller_index.unwrap_or(view.selected_endpoint);
                    match (beside.as_deref(), caller.workspace_id.as_deref()) {
                        (None, Some(workspace)) => view.start_workspace_chat_on(
                            target_index,
                            agent,
                            workspace,
                            carry,
                            false,
                        ),
                        _ => view.start_chat_on_with_focus(
                            target_index,
                            agent,
                            beside.as_deref(),
                            carry,
                            false,
                        ),
                    }
                }
            }
        };
        view.chats.creator = None;
        view.chats.brief = None;
        match started {
            Ok(()) => {
                cx.notify();
                Started::Answered(Response::Chat {
                    reply: Reply::Started {
                        agent: agent.name().into(),
                    },
                })
            }
            Err(error) => Started::failed(error, kept.as_ref()),
        }
    });
    let started = result.unwrap_or_else(|_| {
        Started::Answered(Response::error(ErrorCode::NoWindow, "The window closed"))
    });
    if matches!(started, Started::Answered(Response::Error { .. })) {
        discard(kept, cx);
    }
    started
}

/// Deletes, off the UI thread, a brief no chat will read.
fn discard(brief: Option<Brief>, cx: &App) {
    if let Some(brief) = brief {
        cx.background_executor()
            .spawn(async move { brief.discard() })
            .detach();
    }
}

/// Park a launch while its brief is written or copied, then wait for
/// the first tab when the chat has a space of its own.
pub(super) fn serve_parked(
    call: Call<ChatOp>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Call { caller, op } = call;
    if let ChatOp::Inbox {
        pane,
        action: Some(action),
        until_ms,
    } = op
    {
        return inbox::edit(&caller, pane, action, until_ms, incoming, watches, cx);
    }
    if let ChatOp::Timer {
        seconds: Some(seconds),
        pane,
    } = op
    {
        return timer::set(&caller, pane, seconds, incoming, watches, cx);
    }
    if let ChatOp::Fork { pane, entry } = op {
        return resume::fork(caller, pane, entry, incoming, cx);
    }
    if let ChatOp::Resume {
        cwd,
        pane,
        session,
        search,
        all,
        closed,
    } = op
    {
        let asked = resume::Asked {
            cwd,
            pane,
            session,
            search,
            all,
            closed,
        };
        return resume::serve(caller, asked, incoming, watches, cx);
    }
    if let ChatOp::Switch { agent, model, pane } = op {
        return switch::serve_parked(caller, agent, model, pane, incoming, watches, cx);
    }
    if let ChatOp::Convert { pane } = op {
        return convert::serve_parked(&caller, pane, incoming, watches, cx);
    }
    let timeout = Duration::from_secs(op.wait_seconds());
    let (asked, destination, prompt, no_push) = match op {
        ChatOp::New {
            agent,
            pane,
            model,
            prompt: Some(prompt),
            no_push,
        } => (
            Asked { agent, model },
            Destination::Tab(pane),
            Some(prompt),
            no_push,
        ),
        ChatOp::NewSpace {
            agent,
            label,
            model,
            prompt,
            no_push,
            host,
        } => (
            Asked { agent, model },
            Destination::Space(label, host),
            prompt,
            no_push,
        ),
        op => {
            incoming.respond(serve(Call { caller, op }, cx));
            return;
        }
    };
    if (no_push && prompt.is_none()) || prompt.as_deref().is_some_and(|text| !valid_brief(text)) {
        incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            format!("A brief is text of at most {MAX_BRIEF} bytes"),
        ));
        return;
    }
    let written = prompt.map(|prompt| write_brief(&caller, prompt, no_push, cx));
    let mut opening: Option<Box<Opening>> = None;
    let mut copied: Option<brief_copy::Slot> = None;
    let abandon = brief_copy::Abandon::default();
    watches.add(
        incoming,
        timeout,
        move |cx| {
            if let Some(opening) = &opening {
                return opening.poll(cx);
            }
            let brief = match copied.as_ref().or(written.as_ref()) {
                None => None,
                Some(slot) => match slot.take()? {
                    Ok(brief) => Some(brief),
                    Err(error) => return Some(brief_copy::refusal(&error)),
                },
            };
            match start_new(&caller, asked.clone(), destination.clone(), brief, cx) {
                Started::Copy(copy) if copied.is_none() => {
                    let (brief, target) = *copy;
                    copied = Some(brief_copy::copy(brief, target, abandon.flag(), cx));
                    None
                }
                Started::Opening(wait) => {
                    opening = Some(wait);
                    None
                }
                started => Some(started.answer(cx)),
            }
        },
        Response::error(ErrorCode::Timeout, "Timed out starting the chat"),
        cx,
    );
}

fn write_brief(caller: &Caller, prompt: String, no_push: bool, cx: &mut App) -> brief_copy::Slot {
    let parent = callers_pane(caller).and_then(|key| {
        let handle = window_for(caller, cx).ok()?;
        handle
            .read_with(cx, |view, _| {
                let route =
                    caller_endpoint(view, caller).and_then(|index| view.chat_route_for(index));
                let pane = view.chats.launching_chat_on(&key, route.as_ref())?;
                let transcript = pane.session.transcript();
                let turn = transcript.turn?;
                Some(transcript.delegated_brief().map_or_else(
                    || sheprd_chat_protocol::brief::Delegation {
                        endpoint: pane.target.endpoint.clone(),
                        started_ms: turn.started_ms,
                    },
                    |(root, _)| root.clone(),
                ))
            })
            .ok()
            .flatten()
    });
    let written = brief_copy::Slot::default();
    written.fill(
        async move {
            // Whether the program takes briefs is asked of the one the chat
            // runs: this computer's when it starts here (`BriefUnsupported`),
            // the host's before a copy goes there.
            let mut brief = Brief::write(&prompt, None)?;
            brief.parent = parent;
            brief.no_push = no_push;
            if let Some(owner) = &brief.parent {
                let task = sheprd_chat_protocol::brief::DelegatedTask::new(owner.clone(), &prompt);
                brief.report_launch(Some(task.label));
            }
            Ok(brief)
        },
        cx,
    );
    written
}

/// The caller's own pane, as chats key it: its Herdr pane, or its
/// herdr-core terminal as `core:t7`, so a caller in one moves its own
/// terminal's agent rather than Herdr 1's focused pane.
pub(super) fn callers_pane(caller: &Caller) -> Option<String> {
    crate::control::origin(caller.pane_id.as_deref(), caller.terminal_id.as_deref())
        .map(std::borrow::Cow::into_owned)
}

/// The endpoint holding the caller's own workspace or daemon, when the caller
/// named one, so a command from a background host stays on that host rather
/// than leaking onto the window's currently selected host.
fn caller_endpoint(view: &crate::SheprdWindow, caller: &Caller) -> Option<usize> {
    let target = super::target(caller);
    if caller.workspace_id.is_none() && caller.terminal_id.is_some() {
        return view.control_target(&target, false).map(|(index, _)| index);
    }
    if caller.workspace_id.is_some() {
        for strict in target.strictness() {
            if let Some((index, _)) = view.control_target(&target, *strict) {
                return Some(index);
            }
        }
    }
    target.daemon.and_then(|daemon| {
        view.endpoints.iter().position(|endpoint| {
            endpoint.connection.target.socket_path().ok().as_deref() == Some(daemon)
        })
    })
}

/// How a chat that did not start is reported to the caller.
fn start_code(error: &crate::chat::StartError) -> ErrorCode {
    use crate::chat::StartError;
    match error {
        StartError::AgentMissing(_)
        | StartError::BriefHost(_)
        | StartError::BriefUnsupported
        | StartError::FindUnsupported
        | StartError::ResumeRemote
        | StartError::Disabled
        | StartError::Line
        | StartError::NotLocal
        | StartError::ProgramMissing => ErrorCode::Unsupported,
        StartError::NoWorkspace | StartError::PaneClosed => ErrorCode::NotFound,
        StartError::SlotBusy | StartError::ProgramUnknown | StartError::ResumeStarting => {
            ErrorCode::Busy
        }
        StartError::NotConnected
        | StartError::Request(_)
        | StartError::Response
        | StartError::Timeout => ErrorCode::Failed,
    }
}

mod brief_copy;
mod convert;
mod inbox;
pub(super) mod remote;
mod resume;
mod roles;
mod switch;
mod timer;

mod info {
    use crate::{
        SheprdWindow,
        control::protocol::chat::{ChatInfo, InputMode},
    };
    use sheprd_chat_protocol::Status;

    pub(super) fn infos(view: &SheprdWindow) -> Vec<ChatInfo> {
        view.chats
            .panes()
            .map(|chat| {
                let transcript = chat.session.transcript();
                let mut status = match transcript.status {
                    Status::Starting => "starting",
                    Status::Idle => "idle",
                    Status::Working => "working",
                    Status::Failed { .. } => "failed",
                    Status::Exited { .. } => "exited",
                };
                if chat.target.existing.is_some()
                    && view.live.snapshot.as_ref().is_some_and(|snapshot| {
                        snapshot.agents.iter().any(|agent| {
                            agent.pane_id == chat.target.pane_id
                                && agent.agent_status
                                    == sheprd_client::protocol::AgentStatus::Blocked
                        })
                    })
                {
                    status = "blocked";
                }
                let backend = match &chat.target.surface {
                    crate::chat::Surface::Herdr => sheprd_backend::TerminalBackend::Herdr,
                    crate::chat::Surface::Core(id)
                    | crate::chat::Surface::RemoteCore { terminal: id, .. } => {
                        sheprd_backend::TerminalBackend::owner(id)
                    }
                };
                ChatInfo {
                    creator_pane_id: view
                        .chats
                        .creator_of(chat)
                        .map(|parent| parent.target.pane_id.clone()),
                    backend: Some(backend.name().into()),
                    service: match transcript.service {
                        Some(sheprd_chat_protocol::ChatService::T3Code) => Some("t3_code".into()),
                        _ => None,
                    },
                    pane_id: chat.target.pane_id.clone(),
                    agent: chat.session.agent().to_owned(),
                    input_mode: if chat.target.existing.is_some() {
                        InputMode::Terminal
                    } else if transcript.read_only {
                        InputMode::ReadOnly
                    } else {
                        InputMode::Chat
                    },
                    session_id: transcript
                        .session
                        .as_ref()
                        .map(|session| session.id.clone()),
                    status: status.into(),
                    asleep: transcript.asleep,
                    attached: chat.attached(),
                    shown: view.chats.shown(&chat.target.pane_id),
                    permissions: transcript.permissions.len(),
                    queued: transcript.queued.len(),
                    model: transcript
                        .option(sheprd_chat_protocol::OptionCategory::Model)
                        .map(sheprd_chat_protocol::ConfigOption::current_name),
                    context: transcript
                        .usage
                        .as_ref()
                        .filter(|usage| usage.size > 0)
                        .map(sheprd_chat_protocol::Usage::percent),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
