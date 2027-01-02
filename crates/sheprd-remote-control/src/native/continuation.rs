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
        continuation::{
            CodexPoint, Launch, Parent,
            excerpt::{self, Boundary},
        },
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
        query: Option<String>,
        #[serde(default)]
        closed: bool,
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
    },
    Status {
        ticket: Uuid,
    },
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    WorktreeTurn,
    WorktreeCurrent,
    Provider,
    Context,
    Status,
    Resume,
}

impl Mode {
    fn files(self, plan: &Plan) -> Result<Option<Files>, ApiError> {
        match self {
            Self::WorktreeTurn | Self::WorktreeCurrent => {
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
                let chat = Uuid::parse_str(&parent.thread.to_string())
                    .map_err(|_| ApiError::NotFound)?
                    .as_u128();
                Ok(Some(Files::After(sheprd_vcs::checkpoint::TurnKey {
                    chat,
                    entry: prompt.0,
                })))
            }
            Self::Provider | Self::Context | Self::Status | Self::Resume => Ok(None),
        }
    }
}

enum Source {
    Prompt {
        pane: String,
        workspace_dir: PathBuf,
    },
    Response(String),
}

struct Plan {
    checkout: Option<sheprd_vcs::git::claim::Resolved>,
    fork: Option<CodexPoint>,
    workspace: String,
    folder: PathBuf,
    parent: Option<Parent>,
    source: Option<Source>,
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
            "worktrees":plan.checkout.is_some(),"native":plan.fork.is_some(),"latest":plan.context.latest,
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
        let Some((other, display)) = state.hub.chat(&row.pane).and_then(|c| {
            c.read(|t| {
                let other = t.thread.clone()?;
                let display = thread
                    .parent
                    .as_ref()
                    .filter(|p| p.thread == other.id)
                    .and_then(|p| {
                        t.session
                            .as_ref()?
                            .restored_entries
                            .get(&p.through)
                            .copied()
                    });
                Some((other, display))
            })
        }) else {
            continue;
        };
        let parent = thread.parent.as_ref().filter(|p| p.thread == other.id);
        let child = other.parent.as_ref().filter(|p| p.thread == thread.id);
        if let Some(link) = parent.or(child) {
            links.push(json!({"pane":row.pane,"title":row.title,"through":display.unwrap_or(link.through),"parent":parent.is_some()}));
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
            let dir = folder.clone();
            let (row, context) = blocking(move || history::select(&dir, &id)).await?;
            Plan {
                checkout: None,
                workspace,
                folder,
                parent: None,
                fork: None,
                source: None,
                original: row.agent,
                resume: Some((row.session, PathBuf::from(row.cwd))),
                context,
                agents: Vec::new(),
            }
        }
        Request::Prompt {
            pane,
            session,
            through,
        } => from_chat(state, pane, session, through, Boundary::Prompt).await?,
        Request::Response {
            pane,
            session,
            through,
            ended,
        } => from_chat(state, pane, session, through, Boundary::Response { ended }).await?,
        _ => return Err(ApiError::NotFound),
    };
    plan.agents = super::installed_agents(state.hub.program().as_deref())
        .await
        .unwrap_or_default();
    Ok(plan)
}

async fn from_chat(
    state: &Shared,
    pane: String,
    session: String,
    through: EntryId,
    boundary: Boundary,
) -> Result<Plan, ApiError> {
    let workspace = state
        .hub
        .layout()
        .chat(&pane)
        .ok_or(ApiError::NotFound)?
        .0
        .id
        .clone();
    let workspace_dir = folder(state, &workspace)?;
    let (id, through, original, fork) = state
        .hub
        .chat(&pane)
        .ok_or(ApiError::NotFound)?
        .read_connected(|t| {
            let current = t
                .session
                .as_ref()
                .filter(|s| !t.read_only && s.id == session)
                .ok_or(ApiError::Invalid("Reconnect and choose the message again."))?;
            let through = excerpt::saved_id(current, through);
            let thread = t
                .thread
                .as_ref()
                .ok_or(ApiError::Invalid("This chat has no saved thread."))?;
            let original = excerpt::agent_at(thread, through)
                .ok_or(ApiError::Invalid("The original agent is no longer known."))?;
            let fork = match boundary {
                Boundary::Prompt => None,
                Boundary::Response { .. } => provider_point(thread, &t.status, &session, through),
            };
            Ok::<_, ApiError>((thread.id, through, original, fork))
        })
        .ok_or(ApiError::NotFound)??;
    let eligible = boundary != Boundary::Prompt
        && !state.demo
        && !crate::hub::in_wsl(&workspace)
        && state.hub.fork_root().is_some();
    let path = workspace_dir.clone();
    let (context, checkout, folder) = blocking(move || {
        let context = context::load(id, through, boundary)?;
        let checkout = if eligible {
            workspace::resolve(&path, id)
        } else {
            None
        };
        let folder = match boundary {
            Boundary::Prompt => {
                prompt_folder(&thread::threads_dir().ok_or(ApiError::NotFound)?, id)?
            }
            Boundary::Response { .. } => path,
        };
        Ok((context, checkout, folder))
    })
    .await?;
    let source = match boundary {
        Boundary::Prompt => Source::Prompt {
            pane,
            workspace_dir,
        },
        Boundary::Response { .. } => Source::Response(pane),
    };
    Ok(Plan {
        checkout,
        workspace,
        folder,
        fork,
        parent: Some(Parent {
            thread: id,
            through,
        }),
        source: Some(source),
        original,
        resume: None,
        context,
        agents: Vec::new(),
    })
}

/// A resumed session can run in another worktree. Bind the ticket to
/// the canonical folder recorded by ACP and verify it again before launch.
fn prompt_folder(dir: &std::path::Path, id: ThreadId) -> Result<PathBuf, ApiError> {
    let record =
        thread::Record::read(&thread::record_path(dir, &id)).map_err(|_| ApiError::Folder)?;
    let cwd = record.cwd.canonicalize().map_err(|_| ApiError::Folder)?;
    if record.thread.id != id || !cwd.is_dir() || cwd.to_str().is_none() {
        return Err(ApiError::Folder);
    }
    Ok(cwd)
}

fn provider_point(
    thread: &thread::Thread,
    status: &Status,
    session: &str,
    through: EntryId,
) -> Option<CodexPoint> {
    let current = thread.current()?;
    if *status != Status::Idle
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

async fn execute(state: &Shared, plan: Plan, mode: Mode, agent: Agent) -> Result<Value, ApiError> {
    let (workspace_dir, pane) = match &plan.source {
        Some(Source::Prompt {
            pane,
            workspace_dir,
        }) => {
            if mode != Mode::Context {
                return Err(ApiError::Invalid("A prompt fork requires quoted context."));
            }
            (workspace_dir, Some(pane))
        }
        Some(Source::Response(pane)) => (&plan.folder, Some(pane)),
        None => (&plan.folder, None),
    };
    if folder(state, &plan.workspace)? != *workspace_dir {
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
    if let (Some(pane), Some(parent)) = (pane, &plan.parent) {
        let valid = state
            .hub
            .chat(pane)
            .ok_or(ApiError::NotFound)?
            .read_connected(|t| {
                let Some(thread) = &t.thread else {
                    return false;
                };
                if t.read_only
                    || thread.id != parent.thread
                    || excerpt::agent_at(thread, parent.through) != Some(plan.original)
                {
                    return false;
                }
                match fork {
                    Some(point) => t.session.as_ref().is_some_and(|session| {
                        point.through == parent.through
                            && provider_point(thread, &t.status, &session.id, parent.through)
                                == fork
                    }),
                    None => true,
                }
            });
        if valid != Some(true) {
            return Err(ApiError::Invalid(
                "The original chat changed. Preview again.",
            ));
        }
    }
    let files = mode.files(&plan)?;
    let mut cleanup = None;
    let (start, cwd, agent) = if mode == Mode::Resume {
        let (session, path) = plan.resume.ok_or(ApiError::NotFound)?;
        if let Some(pane) = history::running(state, &session) {
            return Ok(json!({"state":"open","pane":pane}));
        }
        let dir = plan.folder.clone();
        let verify = path.clone();
        let original = session.clone();
        let agent = plan.original;
        blocking(move || history::verify(&dir, &verify, &original, agent)).await?;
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
        let quote = context::quote(text)?;
        let dir = thread::threads_dir().ok_or(ApiError::NotFound)?;
        let program = state.hub.program().ok_or(ApiError::NotFound)?;
        let id = ThreadId::random();
        let cwd = plan.folder.clone();
        let base = dir.clone();
        let root = state.hub.fork_root();
        let destination = blocking(move || {
            if !sheprd_client::agent_choice::offers(&program, thread::continuation::OPTION) {
                return Err(ApiError::Invalid(
                    "Update sheprd-acp on this computer first.",
                ));
            }
            if matches!(plan.source, Some(Source::Prompt { .. })) {
                let parent = plan.parent.as_ref().ok_or(ApiError::NotFound)?;
                if prompt_folder(&base, parent.thread)? != cwd {
                    return Err(ApiError::Invalid("Chat folder changed. Preview again."));
                }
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
        let cwd = if files.is_some() {
            destination
        } else {
            plan.folder
        };
        (Continuation::New(id), cwd, agent)
    };
    let expected = start.clone();
    let cwd = cwd.to_str().ok_or(ApiError::Folder)?;
    let pane = if files.is_some() {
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
    Ok(json!({"state":"done","pane":pane}))
}

pub(crate) async fn handle(
    State(state): State<Shared>,
    Device(device): Device,
    Json(request): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(match request {
        Request::Links { pane } => links(&state, &pane)?,
        Request::History {
            workspace,
            query,
            closed,
        } => {
            let dir = folder(&state, &workspace)?;
            let query = query.unwrap_or_default();
            if query.len() > 1024 {
                return Err(ApiError::Invalid("Search is too long."));
            }
            let rows = blocking(move || history::read(&state, &dir, &query, closed)).await?;
            json!({"sessions":rows, "searched":true, "closed":closed})
        }
        Request::Status { ticket } => state.continuations.status(&device, ticket)?,
        Request::Open {
            ticket,
            mode,
            agent,
        } => {
            if let Some(plan) = state.continuations.begin(&device, ticket, mode)? {
                let host = state.clone();
                tokio::spawn(async move {
                    let result = execute(&host, *plan, mode, agent).await;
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
