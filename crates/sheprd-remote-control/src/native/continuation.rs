//! Paired-device history and independent conversations. A preview is a
//! short-lived capability for exactly the bytes shown to this device.
//! Launch outlives the HTTP request; polling never repeats the operation.
mod context;
mod history;
#[cfg(test)]
mod tests;

use super::chat_moves::workspace::{self, Files, ForkWorkspace, GitWorkspace};
use crate::{
    control::DeviceId,
    hub::Continuation,
    web::{ApiError, Device, Shared},
};
use axum::{Json, extract::State};
use serde::Deserialize;
use serde_json::{Value, json};
use sheprd_chat_protocol::{
    Agent, EntryId, Status,
    thread::{
        self, ThreadId,
        continuation::{CodexPoint, Launch, Parent},
    },
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Request {
    History {
        workspace: String,
    },
    Session {
        workspace: String,
        id: String,
    },
    Prompt {
        pane: String,
        session: String,
        through: EntryId,
    },
    Response {
        pane: String,
        session: String,
        through: EntryId,
        ended: u64,
    },
    Links {
        pane: String,
    },
    Open {
        ticket: Uuid,
        mode: Mode,
        agent: Agent,
        /// Clients without shared drafts keep the text in their local composer.
        #[serde(default)]
        local_draft: bool,
    },
    Status {
        ticket: Uuid,
    },
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    WorktreeBefore,
    WorktreeTurn,
    WorktreeCurrent,
    Provider,
    Context,
    Status,
    Resume,
}

fn turn_key(
    thread: ThreadId,
    prompt: EntryId,
) -> Result<sheprd_vcs::checkpoint::TurnKey, ApiError> {
    Ok(sheprd_vcs::checkpoint::TurnKey {
        chat: Uuid::parse_str(&thread.to_string())
            .map_err(|_| ApiError::NotFound)?
            .as_u128(),
        entry: prompt.0,
    })
}

impl Mode {
    fn files(self, plan: &Plan) -> Result<Option<Files>, ApiError> {
        let editing = plan.context.draft.is_some();
        if editing && !matches!(self, Self::Context | Self::WorktreeBefore)
            || !editing && self == Self::WorktreeBefore
        {
            return Err(ApiError::Invalid("Choose a mode offered by this preview."));
        }
        match self {
            Self::WorktreeBefore | Self::WorktreeTurn | Self::WorktreeCurrent => {
                let parent = plan.parent.as_ref().ok_or(ApiError::NotFound)?;
                if plan.checkout.is_none() || plan.source.is_none() {
                    return Err(ApiError::Invalid(
                        "This chat has no available Git checkout.",
                    ));
                }
                if self == Self::WorktreeCurrent {
                    return Ok(Some(Files::CurrentTracked));
                }
                let prompt = plan
                    .context
                    .prompt
                    .ok_or(ApiError::Invalid("No saved prompt for this response."))?;
                let key = turn_key(parent.thread, prompt)?;
                if self == Self::WorktreeBefore {
                    return Ok(Some(Files::Before(
                        key,
                        plan.baseline
                            .clone()
                            .ok_or(ApiError::Invalid("No checkpoint before this prompt."))?,
                    )));
                }
                Ok(Some(Files::After(key)))
            }
            Self::Provider | Self::Context | Self::Status | Self::Resume => Ok(None),
        }
    }
}

struct Plan {
    baseline: Option<String>,
    checkout: Option<sheprd_vcs::git::claim::Resolved>,
    fork: Option<CodexPoint>,
    workspace: String,
    folder: PathBuf,
    parent: Option<Parent>,
    source: Option<String>,
    original: Agent,
    resume: Option<(String, PathBuf)>,
    context: context::Context,
    agents: Vec<Agent>,
}

enum Phase {
    Ready(Box<Plan>),
    Running(Option<String>),
    Done(Value),
}
struct Ticket {
    device: DeviceId,
    time: Instant,
    phase: Phase,
}
#[derive(Default)]
pub(crate) struct Requests(Mutex<HashMap<Uuid, Ticket>>);

impl Requests {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Ticket>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, t| {
            matches!(t.phase, Phase::Running(_)) || t.time.elapsed() < Duration::from_secs(600)
        });
        all
    }

    fn remember(&self, device: DeviceId, plan: Plan) -> Result<Value, ApiError> {
        let mut all = self.lock();
        if all.len() >= 128 {
            let oldest = all
                .iter()
                .filter(|(_, t)| matches!(t.phase, Phase::Ready(_)))
                .min_by_key(|(_, t)| t.time)
                .map(|(id, _)| *id)
                .ok_or(ApiError::Invalid(
                    "Too many recent requests. Try again later.",
                ))?;
            all.remove(&oldest);
        }
        let ticket = Uuid::new_v4();
        let reply = json!({"ticket":ticket,"agent":plan.original,"agents":plan.agents,"text":plan.context.text,
            "worktrees":if plan.context.draft.is_some() {plan.baseline.is_some()} else {plan.checkout.is_some()},"native":plan.fork.is_some(),"latest":plan.context.latest,
            "latest_truncated":plan.context.latest_truncated,"omitted":plan.context.omitted,
            "folder":plan.folder.file_name().unwrap_or_default().to_string_lossy()});
        all.insert(
            ticket,
            Ticket {
                device,
                time: Instant::now(),
                phase: Phase::Ready(Box::new(plan)),
            },
        );
        Ok(reply)
    }

    fn status(&self, device: &DeviceId, id: Uuid) -> Result<Value, ApiError> {
        let all = self.lock();
        let item = all
            .get(&id)
            .filter(|t| &t.device == device)
            .ok_or(ApiError::NotFound)?;
        Ok(match &item.phase {
            Phase::Ready(_) => json!({"state":"ready"}),
            Phase::Running(_) => json!({"state":"opening"}),
            Phase::Done(reply) => reply.clone(),
        })
    }

    fn begin(
        &self,
        device: &DeviceId,
        id: Uuid,
        mode: Mode,
    ) -> Result<Option<Box<Plan>>, ApiError> {
        let mut all = self.lock();
        let item = all
            .get(&id)
            .filter(|t| &t.device == device)
            .ok_or(ApiError::NotFound)?;
        let Phase::Ready(plan) = &item.phase else {
            return Ok(None);
        };
        let session = if mode == Mode::Resume {
            let (session, _) = plan.resume.as_ref().ok_or(ApiError::NotFound)?;
            if all
                .values()
                .any(|t| matches!(&t.phase,Phase::Running(Some(s)) if s==session))
            {
                return Err(ApiError::Invalid(
                    "This session is already opening. Check Agent history.",
                ));
            }
            Some(session.clone())
        } else {
            None
        };
        let item = all.get_mut(&id).ok_or(ApiError::NotFound)?;
        let Phase::Ready(plan) = std::mem::replace(&mut item.phase, Phase::Running(session)) else {
            return Ok(None);
        };
        Ok(Some(plan))
    }
}

fn folder(state: &Shared, workspace: &str) -> Result<PathBuf, ApiError> {
    state
        .hub
        .layout()
        .workspace(workspace)
        .and_then(|w| w.checkout_folder())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(ApiError::Invalid("Open a project workspace first."))
}

fn links(state: &Shared, pane: &str) -> Result<Value, ApiError> {
    let thread = state
        .hub
        .chat(pane)
        .and_then(|chat| chat.read(|t| t.thread.clone()))
        .ok_or(ApiError::NotFound)?;
    let mut links = Vec::new();
    for row in state.hub.layout().chats() {
        let Some(other) = state
            .hub
            .chat(&row.pane)
            .and_then(|c| c.read(|t| t.thread.clone()))
        else {
            continue;
        };
        let parent = thread.parent.as_ref().filter(|p| p.thread == other.id);
        let child = other.parent.as_ref().filter(|p| p.thread == thread.id);
        if let Some(link) = parent.or(child) {
            links.push(json!({"pane":row.pane,"title":row.title,"through":link.through,"parent":parent.is_some()}));
        }
    }
    Ok(json!({"links":links,"has_parent":thread.parent.is_some()}))
}

async fn blocking<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let permit = SLOTS
        .try_acquire()
        .map_err(|_| ApiError::Invalid("History is busy. Try again."))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read()
    })
    .await
    .map_err(|_| ApiError::Invalid("The history reader stopped."))?
}

async fn prepare(state: &Shared, request: Request) -> Result<Plan, ApiError> {
    let mut plan = match request {
        Request::Session { workspace, id } => {
            let folder = folder(state, &workspace)?;
            let (s, dir) = (state.clone(), folder.clone());
            let (row, context) = blocking(move || {
                history::read(&s, &dir, Some(&id))?
                    .1
                    .ok_or(ApiError::NotFound)
            })
            .await?;
            Plan {
                baseline: None,
                checkout: None,
                workspace,
                folder,
                parent: None,
                fork: None,
                source: None,
                original: row.agent.name().parse().map_err(|_| ApiError::NotFound)?,
                resume: Some((
                    row.native_id,
                    PathBuf::from(row.cwd.ok_or(ApiError::NotFound)?),
                )),
                context,
                agents: Vec::new(),
            }
        }
        Request::Prompt {
            pane,
            session,
            through,
        } => {
            live(
                state,
                pane,
                session,
                through,
                context::Boundary::BeforePrompt,
            )
            .await?
        }
        Request::Response {
            pane,
            session,
            through,
            ended,
        } => {
            live(
                state,
                pane,
                session,
                through,
                context::Boundary::AfterResponse(ended),
            )
            .await?
        }
        _ => return Err(ApiError::NotFound),
    };
    plan.agents = super::installed_agents(state.hub.program().as_deref())
        .await
        .unwrap_or_default();
    Ok(plan)
}

async fn live(
    state: &Shared,
    pane: String,
    session: String,
    through: EntryId,
    boundary: context::Boundary,
) -> Result<Plan, ApiError> {
    let workspace = state
        .hub
        .layout()
        .chat(&pane)
        .ok_or(ApiError::NotFound)?
        .0
        .id
        .clone();
    let folder = folder(state, &workspace)?;
    let view = state.hub.chat(&pane).ok_or(ApiError::NotFound)?.view();
    let t = view.transcript;
    let info = t
        .session
        .as_ref()
        .filter(|s| s.id == session)
        .ok_or(ApiError::NotFound)?;
    if !view.connected || t.read_only || t.brief(through).is_some() {
        return Err(ApiError::Invalid("Reconnect and choose the message again."));
    }
    let through = info.saved_entry(through);
    let thread = t
        .thread
        .ok_or(ApiError::Invalid("This chat has no saved thread."))?;
    let original = thread.agent_at(through).ok_or(ApiError::NotFound)?;
    let fork = match boundary {
        context::Boundary::BeforePrompt => None,
        context::Boundary::AfterResponse(_) => provider_point(&thread, t.status, &session, through),
    };
    let id = thread.id;
    let eligible =
        !state.demo && !crate::hub::in_wsl(&workspace) && state.hub.fork_root().is_some();
    let path = folder.clone();
    let (context, checkout, baseline) = blocking(move || {
        let context = context::load(id, through, boundary)?;
        let checkout = if eligible {
            workspace::resolve(&path, id)
        } else {
            None
        };
        let baseline = match (&checkout, &context.draft) {
            (Some(source), Some(_)) => workspace::baseline(source, turn_key(id, through)?),
            _ => None,
        };
        Ok((context, checkout, baseline))
    })
    .await?;
    Ok(Plan {
        baseline,
        checkout,
        workspace,
        folder,
        fork,
        parent: Some(Parent {
            thread: id,
            through,
        }),
        source: Some(pane),
        original,
        resume: None,
        context,
        agents: Vec::new(),
    })
}

fn provider_point(
    thread: &thread::Thread,
    status: Status,
    session: &str,
    through: EntryId,
) -> Option<CodexPoint> {
    let current = thread.current()?;
    if status != Status::Idle
        || current.agent != Agent::Codex
        || current.session.as_deref() != Some(session)
        || current.after.is_some_and(|after| after >= through)
    {
        return None;
    }
    let session = session.parse::<Uuid>().ok()?;
    thread
        .codex_points
        .iter()
        .copied()
        .find(|point| point.session == session && point.through == through)
}

async fn execute(
    state: &Shared,
    plan: Plan,
    mode: Mode,
    agent: Agent,
    local_draft: bool,
) -> Result<Value, ApiError> {
    if folder(state, &plan.workspace)? != plan.folder {
        return Err(ApiError::Invalid("Workspace changed. Preview again."));
    }
    let fork = if mode == Mode::Provider {
        Some(
            plan.fork
                .filter(|_| agent == Agent::Codex && plan.parent.is_some() && plan.source.is_some())
                .ok_or(ApiError::Invalid(
                    "This response is not available for a Codex fork.",
                ))?,
        )
    } else {
        None
    };
    if let (Some(pane), Some(parent)) = (&plan.source, &plan.parent) {
        let view = state.hub.chat(pane).ok_or(ApiError::NotFound)?.view();
        if let Some(point) = fork {
            let current = view.transcript.thread.as_ref().and_then(|t| {
                provider_point(
                    t,
                    view.transcript.status,
                    &view.transcript.session.as_ref()?.id,
                    parent.through,
                )
            });
            if current != fork || point.through != parent.through {
                return Err(ApiError::Invalid(
                    "Codex changed or is still working. Preview again.",
                ));
            }
        }
        if !view.connected
            || view.transcript.read_only
            || view.transcript.thread.as_ref().map(|t| t.id) != Some(parent.thread)
        {
            return Err(ApiError::Invalid(
                "The original chat changed. Preview again.",
            ));
        }
    }
    let files = mode.files(&plan)?;
    let isolated = files.is_some();
    let mut cleanup = None;
    let mut returned_draft = None;
    let (start, cwd, agent) = if mode == Mode::Resume {
        let (session, path) = plan.resume.ok_or(ApiError::NotFound)?;
        if let Some(pane) = history::running(state, &session) {
            return Ok(json!({"state":"open","pane":pane}));
        }
        let dir = plan.folder.clone();
        let verify = path.clone();
        let original = session.clone();
        blocking(move || history::verify(&dir, &verify, &original)).await?;
        if let Some(pane) = history::running(state, &session) {
            return Ok(json!({"state":"open","pane":pane}));
        }
        (Continuation::Resume(session), path, plan.original)
    } else {
        if !plan.agents.contains(&agent) {
            return Err(ApiError::Invalid("This agent is not installed."));
        }
        let text = match mode {
            Mode::Status => &plan.context.latest,
            _ => &plan.context.text,
        };
        let mut draft = plan.context.draft;
        let editing = draft.is_some();
        if local_draft {
            returned_draft = draft.take();
        }
        let quote = if editing && text.is_empty() {
            String::new()
        } else {
            context::quote(text)?
        };
        let dir = thread::threads_dir().ok_or(ApiError::NotFound)?;
        let program = state.hub.program().ok_or(ApiError::NotFound)?;
        let id = ThreadId::random();
        let cwd = plan.folder.clone();
        let base = dir.clone();
        let root = state.hub.fork_root();
        let destination = blocking(move || {
            let option = if editing {
                thread::continuation::EDIT_OPTION
            } else {
                thread::continuation::OPTION
            };
            if !sheprd_client::agent_choice::offers(&program, option) {
                return Err(ApiError::Invalid(
                    "Update sheprd-acp on this computer first.",
                ));
            }
            let cwd = if let Some(files) = files {
                let source = plan.checkout.as_ref().ok_or(ApiError::Folder)?;
                let parent = plan.parent.as_ref().ok_or(ApiError::NotFound)?;
                if workspace::resolve(&cwd, parent.thread).as_ref() != Some(source) {
                    return Err(ApiError::Invalid("Source changed. Preview again."));
                }
                GitWorkspace {
                    root: root.ok_or(ApiError::Folder)?,
                }
                .materialize(source, files)?
            } else {
                cwd
            };
            let cwd = cwd.canonicalize().map_err(|_| ApiError::Folder)?;
            Launch {
                draft,
                fork,
                agent,
                cwd: cwd.clone(),
                parent: plan.parent,
                quote,
            }
            .write(&base, id)
            .map_err(|_| ApiError::Invalid("Could not save private context."))?;
            Ok(cwd)
        })
        .await?;
        cleanup = Some((dir, id));
        let cwd = if isolated { destination } else { plan.folder };
        (Continuation::New(id), cwd, agent)
    };
    let expected = start.clone();
    let cwd = cwd.to_str().ok_or(ApiError::Folder)?;
    let pane = if isolated {
        state.hub.open_fork(cwd, agent, start).await
    } else {
        state
            .hub
            .continue_chat(&plan.workspace, agent, Some(cwd), Some(start))
            .await
    };
    let ready = match &pane {
        Ok(pane) => state.hub.chat_ready(pane, crate::web::NEW_CHAT_WAIT).await,
        Err(_) => false,
    };
    if let Some((dir, id)) = cleanup {
        Launch::discard(&dir, id)
    }
    let pane = pane?;
    if !ready && fork.is_some() {
        return Err(ApiError::Invalid(
            "Fork unconfirmed. Check the new tab and Codex version before trying again.",
        ));
    }
    if !ready {
        return Err(ApiError::Invalid(
            "Opening unconfirmed. Check the workspace before trying again.",
        ));
    }
    let link = state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    if !link.read(|t| {
        matches!(t.status, Status::Idle)
            && t.session.as_ref().is_some_and(|session| match &expected {
                Continuation::Resume(id) => &session.id == id,
                Continuation::New(id) => t.thread.as_ref().is_some_and(|thread| thread.id == *id),
            })
    }) {
        return Err(ApiError::Invalid(
            "The agent did not open the session. Check the new tab.",
        ));
    }
    let mut result = json!({"state":"done","pane":pane});
    if let Some(text) = returned_draft {
        result["draft"] = Value::String(text);
    }
    Ok(result)
}

pub(crate) async fn handle(
    State(state): State<Shared>,
    Device(device): Device,
    Json(request): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(match request {
        Request::Links { pane } => links(&state, &pane)?,
        Request::History { workspace } => {
            let dir = folder(&state, &workspace)?;
            let rows = blocking(move || Ok(history::read(&state, &dir, None)?.0)).await?;
            json!({"sessions":rows})
        }
        Request::Status { ticket } => state.continuations.status(&device, ticket)?,
        Request::Open {
            ticket,
            mode,
            agent,
            local_draft,
        } => {
            if let Some(plan) = state.continuations.begin(&device, ticket, mode)? {
                let host = state.clone();
                tokio::spawn(async move {
                    let result = execute(&host, *plan, mode, agent, local_draft).await;
                    let reply = match result {
                        Ok(reply) => reply,
                        Err(error) => json!({"state":"failed","error":error.to_string()}),
                    };
                    if let Some(item) = host.continuations.lock().get_mut(&ticket) {
                        item.phase = Phase::Done(reply);
                        item.time = Instant::now();
                    }
                });
            }
            state.continuations.status(&device, ticket)?
        }
        other => state
            .continuations
            .remember(device, prepare(&state, other).await?)?,
    }))
}
