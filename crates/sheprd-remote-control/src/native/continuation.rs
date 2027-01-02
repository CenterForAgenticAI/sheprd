//! Paired-device history and independent conversations. A preview is a
//! short-lived capability for exactly the bytes shown to this device.
//! Launch outlives the HTTP request; polling never repeats the operation.
mod context;
mod history;
#[cfg(test)]
mod tests;

use super::chat_moves::workspace::{self, Files, GitWorkspace};
use crate::{
    control::DeviceId,
    hub::{Chat, Continuation},
    web::{ApiError, Device, Shared},
};
use axum::{Json, extract::State};
use serde::Deserialize;
use serde_json::{Value, json};
use sheprd_chat_protocol::{
    Agent, EntryId, Status,
    thread::{
        self, ThreadId,
        continuation::{CodexPoint, Launch, Parent, excerpt::Boundary},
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
    EditPrompt {
        pane: String,
        session: String,
        through: EntryId,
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
        if plan
            .source
            .as_ref()
            .is_some_and(|s| s.boundary == Boundary::Prompt)
            && self != Self::Context
        {
            return Err(ApiError::Invalid("A prompt fork requires quoted context."));
        }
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

struct LiveSource {
    pane: String,
    boundary: Boundary,
    root: PathBuf,
    cwd: PathBuf,
}

struct Plan {
    baseline: Option<String>,
    checkout: Option<sheprd_vcs::git::claim::Resolved>,
    fork: Option<CodexPoint>,
    workspace: String,
    folder: PathBuf,
    parent: Option<Parent>,
    source: Option<LiveSource>,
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
        let folder = plan.source.as_ref().map_or(&plan.folder, |s| &s.cwd);
        let reply = json!({"ticket":ticket,"agent":plan.original,"agents":plan.agents,"text":plan.context.text,
            "worktrees":if plan.context.draft.is_some() {plan.baseline.is_some()} else {plan.checkout.is_some()},"native":plan.fork.is_some(),"latest":plan.context.latest,
            "latest_truncated":plan.context.latest_truncated,"omitted":plan.context.omitted,
            "folder":folder.file_name().unwrap_or_default().to_string_lossy()});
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
    let relation = |pane: &str| {
        state
            .hub
            .chat(pane)?
            .read_continuation(|_, _, thread| thread.map(|t| (t.id, t.parent.clone())))
    };
    let (id, parent_link) = relation(pane).ok_or(ApiError::NotFound)?;
    let mut links = Vec::new();
    for row in state.hub.layout().chats() {
        let Some((other, child_link)) = relation(&row.pane) else {
            continue;
        };
        let parent = parent_link.as_ref().filter(|p| p.thread == other);
        let child = child_link.as_ref().filter(|p| p.thread == id);
        if let Some(link) = parent.or(child) {
            links.push(json!({"pane":row.pane,"title":row.title,"through":link.through,"parent":parent.is_some()}));
        }
    }
    Ok(json!({"links":links,"has_parent":parent_link.is_some()}))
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
                baseline: None,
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
        } => live(state, pane, session, through, Boundary::Prompt).await?,
        Request::EditPrompt {
            pane,
            session,
            through,
        } => live(state, pane, session, through, Boundary::BeforePrompt).await?,
        Request::Response {
            pane,
            session,
            through,
            ended,
        } => live(state, pane, session, through, Boundary::Response { ended }).await?,
        _ => return Err(ApiError::NotFound),
    };
    plan.agents = super::installed_agents(state.hub.program().as_deref())
        .await
        .unwrap_or_default();
    Ok(plan)
}

impl LiveSource {
    fn read(
        pane: String,
        folder: &std::path::Path,
        id: ThreadId,
        boundary: Boundary,
    ) -> Result<Self, ApiError> {
        let dir = thread::threads_dir().ok_or(ApiError::NotFound)?;
        Self::read_from(&dir, pane, folder, id, boundary)
    }

    fn read_from(
        dir: &std::path::Path,
        pane: String,
        folder: &std::path::Path,
        id: ThreadId,
        boundary: Boundary,
    ) -> Result<Self, ApiError> {
        let record =
            thread::Record::read(&thread::record_path(dir, &id)).map_err(|_| ApiError::NotFound)?;
        if record.thread.id != id {
            return Err(ApiError::NotFound);
        }
        Self::bind(pane, folder, record.cwd, boundary)
    }

    fn bind(
        pane: String,
        folder: &std::path::Path,
        cwd: PathBuf,
        boundary: Boundary,
    ) -> Result<Self, ApiError> {
        let root = folder.canonicalize().map_err(|_| ApiError::Folder)?;
        // A resumed provider can fork in a different checkout. An edit
        // must stay in the workspace whose files the preview offers.
        let cwd = if boundary == Boundary::Prompt {
            cwd.canonicalize().map_err(|_| ApiError::Folder)?
        } else {
            cwd
        };
        if (boundary != Boundary::Prompt && !cwd.starts_with(&root))
            || cwd.to_str().is_none()
            || !cwd.is_dir()
            || cwd.canonicalize().map_err(|_| ApiError::Folder)? != cwd
        {
            return Err(ApiError::Invalid(
                "The chat folder no longer matches this workspace.",
            ));
        }
        Ok(Self {
            pane,
            root,
            cwd,
            boundary,
        })
    }
}

struct Selection {
    parent: Parent,
    original: Agent,
    fork: Option<CodexPoint>,
}

fn selection(
    chat: &Chat,
    session: &str,
    through: EntryId,
    boundary: Boundary,
) -> Result<Selection, ApiError> {
    chat.read_continuation(|connected, t, thread| {
        let info = t
            .session
            .as_ref()
            .filter(|s| s.id == session)
            .ok_or(ApiError::NotFound)?;
        if !connected
            || t.read_only
            || (boundary == Boundary::BeforePrompt && t.brief(through).is_some())
        {
            return Err(ApiError::Invalid("Reconnect and choose the message again."));
        }
        let through = info.saved_entry(through);
        let thread = thread.ok_or(ApiError::Invalid("This chat has no saved thread."))?;
        let original = thread.agent_at(through).ok_or(ApiError::NotFound)?;
        let fork = match boundary {
            Boundary::Prompt | Boundary::BeforePrompt => None,
            Boundary::Response { .. } => provider_point(thread, &t.status, session, through),
        };
        Ok(Selection {
            parent: Parent {
                thread: thread.id,
                through,
            },
            original,
            fork,
        })
    })
}

async fn live(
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
    let folder = folder(state, &workspace)?;
    let chat = state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    let Selection {
        parent,
        original,
        fork,
    } = selection(&chat, &session, through, boundary)?;
    let Parent {
        thread: id,
        through,
    } = parent;
    let eligible = boundary != Boundary::Prompt
        && !state.demo
        && !crate::hub::in_wsl(&workspace)
        && state.hub.fork_root().is_some();
    let path = folder.clone();
    let (context, checkout, baseline, source) = blocking(move || {
        let source = LiveSource::read(pane, &path, id, boundary)?;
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
        Ok((context, checkout, baseline, source))
    })
    .await?;
    Ok(Plan {
        baseline,
        checkout,
        workspace,
        folder,
        fork,
        parent: Some(parent),
        source: Some(source),
        original,
        resume: None,
        context,
        agents: Vec::new(),
    })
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

/// A native daemon claims its own thread ID for the worker. In that
/// case the one-use ticket identifies the launch file only. Always
/// verify the parent as well, so a stale pane cannot receive a draft.
fn destination_matches(
    chat: &Chat,
    pane: &str,
    expected: &Continuation,
    parent: Option<&Parent>,
) -> bool {
    chat.read_continuation(|connected, t, thread| {
        if !connected || t.status != Status::Idle || t.session.is_none() {
            return false;
        }
        match expected {
            Continuation::Resume(id) => t.session.as_ref().is_some_and(|session| &session.id == id),
            Continuation::New(id) => thread.is_some_and(|thread| {
                thread.id == crate::hub::daemon_thread(pane).unwrap_or(*id)
                    && thread.parent.as_ref() == parent
            }),
        }
    })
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
    if let (Some(source), Some(parent)) = (&plan.source, &plan.parent) {
        state
            .hub
            .chat(&source.pane)
            .ok_or(ApiError::NotFound)?
            .read_continuation(|connected, t, thread| {
                if !connected
                    || t.read_only
                    || thread.is_none_or(|t| {
                        t.id != parent.thread || t.agent_at(parent.through) != Some(plan.original)
                    })
                {
                    return Err(ApiError::Invalid(
                        "The original chat changed. Preview again.",
                    ));
                }
                if let Some(point) = fork {
                    let current = thread.and_then(|thread| {
                        provider_point(thread, &t.status, &t.session.as_ref()?.id, parent.through)
                    });
                    if current != Some(point) || point.through != parent.through {
                        return Err(ApiError::Invalid(
                            "Codex changed or is still working. Preview again.",
                        ));
                    }
                }
                Ok(())
            })?;
    }
    let expected_parent = plan.parent.clone();
    let files = mode.files(&plan)?;
    let launcher = if files.is_some() {
        Some(state.hub.prepare_fork(agent).await?)
    } else {
        None
    };
    let mut branch = None;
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
        let (destination, created) = blocking(move || {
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
            let cwd = if let (Some(source), Some(parent)) = (plan.source, &plan.parent) {
                let current = LiveSource::read(source.pane, &cwd, parent.thread, source.boundary)?;
                if current.root != source.root || current.cwd != source.cwd {
                    return Err(ApiError::Invalid("Source folder changed. Preview again."));
                }
                current.cwd
            } else {
                cwd
            };
            let parent_id = plan.parent.as_ref().map(|p| p.thread);
            let save = |path: &std::path::Path| {
                Launch {
                    draft,
                    fork,
                    agent,
                    cwd: path.to_owned(),
                    parent: plan.parent,
                    quote,
                }
                .write(&base, id)
            };
            let Some(files) = files else {
                let cwd = cwd.canonicalize().map_err(|_| ApiError::Folder)?;
                cwd.to_str().ok_or(ApiError::Folder)?;
                save(&cwd).map_err(|_| ApiError::Invalid("Could not save private context."))?;
                return Ok((cwd, None));
            };
            let source = plan.checkout.as_ref().ok_or(ApiError::Folder)?;
            if workspace::resolve(&cwd, parent_id.ok_or(ApiError::NotFound)?).as_ref()
                != Some(source)
            {
                return Err(ApiError::Invalid("Source changed. Preview again."));
            }
            let workspace = GitWorkspace {
                root: root.ok_or(ApiError::Folder)?,
            };
            let created = workspace
                .materialize(source, files, save)
                .inspect_err(|_| Launch::discard(&base, id))?;
            Ok((created.path, Some(created.branch)))
        })
        .await?;
        branch = created;
        cleanup = Some((dir, id));
        (Continuation::New(id), destination, agent)
    };
    let expected = start.clone();
    let cwd = cwd.to_str().ok_or(ApiError::Folder)?;
    let pane = if let Some(launcher) = launcher {
        state.hub.open_fork(cwd, launcher, start).await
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
    // Once submitted the core may have opened a tab even on timeout.
    // Never remove a potentially active checkout.
    if !ready && let Some(branch) = branch {
        return Err(ApiError::ForkRetained(branch));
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
    if !state
        .hub
        .chat(&pane)
        .is_some_and(|link| destination_matches(&link, &pane, &expected, expected_parent.as_ref()))
    {
        if let Some(branch) = branch {
            return Err(ApiError::ForkRetained(branch));
        }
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
