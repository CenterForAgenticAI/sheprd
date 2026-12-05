//! The made-up world a demo opens on: projects, their workspaces and tabs,
//! and the agents and shells at work in them, one scene for each demo host.
//! Every name is invented.

mod scenes;

use crate::{
    script::{Agent, Ending, Shell},
    world::{Program, Term, World},
};
use sheprd_backend::TerminalId;
use sheprd_session::{
    panes::{Axis, Panes},
    spaces::{DOC, Edit, Spaces, Tab, Workspace},
};
use std::{collections::BTreeMap, path::Path};

/// What a demo host opens with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// The demo's own computer: a web product's API, front end, and
    /// infrastructure.
    Studio,
    /// A Linux build machine: a training pipeline and its data jobs.
    BuildBox,
    /// A cloud sandbox: a landing page and the docs site.
    Sprite,
}

impl Scene {
    /// Every scene, the demo's own computer first.
    pub const ALL: [Self; 3] = [Self::Studio, Self::BuildBox, Self::Sprite];

    /// The projects it shows, as folders under the host's `projects`.
    pub fn projects(self) -> &'static [&'static str] {
        match self {
            Self::Studio => &["acme-api", "acme-web", "infra"],
            Self::BuildBox => &["ml-pipeline", "data-etl"],
            Self::Sprite => &["landing-page", "docs-site"],
        }
    }

    /// The host's name.
    pub fn host(self) -> &'static str {
        match self {
            Self::Studio => "demo-studio",
            Self::BuildBox => "build-box",
            Self::Sprite => "gpu-sprite",
        }
    }
}

/// Fills `world` with `scene`, its projects under `projects`.
pub(crate) fn populate(
    world: &mut World,
    scene: Scene,
    projects: &Path,
    chats: Option<&Path>,
) -> Result<(), crate::Error> {
    let mut builder = Builder {
        world,
        projects,
        chats,
        spaces: Spaces::default(),
        workspaces: 0,
        tabs: 0,
    };
    match scene {
        Scene::Studio => scenes::studio(&mut builder)?,
        Scene::BuildBox => scenes::build_box(&mut builder)?,
        Scene::Sprite => scenes::sprite(&mut builder)?,
    }
    let value = builder.spaces.to_value()?;
    builder.world.set_doc(DOC, value);
    Ok(())
}

/// Adds a scene's terminals to the world and its workspaces and tabs to
/// the shared document.
pub(crate) struct Builder<'a> {
    world: &'a mut World,
    projects: &'a Path,
    chats: Option<&'a Path>,
    spaces: Spaces,
    workspaces: u32,
    tabs: u32,
}

impl Builder<'_> {
    /// A workspace for `project`; its folder's path, for its terminals.
    fn workspace(&mut self, project: &str) -> Result<(String, String), crate::Error> {
        self.workspaces += 1;
        let id = format!("space-{}", self.workspaces);
        let cwd = self.projects.join(project).to_string_lossy().into_owned();
        self.spaces.apply(Edit::KeepWorkspace(Workspace {
            id: id.clone(),
            label: project.to_owned(),
            custom: false,
            cwd: cwd.clone(),
        }))?;
        Ok((id, cwd))
    }

    fn terminal(
        &mut self,
        cwd: &str,
        argv: &[&str],
        program: Program,
    ) -> Result<TerminalId, crate::Error> {
        let address = self.world.address();
        self.world.add(Term::new(&address, cwd, argv, program));
        TerminalId::new(address).map_err(|_| crate::Error::Scenario)
    }

    fn agent(
        &mut self,
        cwd: &str,
        command: &str,
        agent: Agent,
    ) -> Result<TerminalId, crate::Error> {
        self.terminal(cwd, &[command], Program::Agent(agent))
    }

    fn shell(
        &mut self,
        cwd: &str,
        command: &str,
        output: &[&str],
    ) -> Result<TerminalId, crate::Error> {
        self.terminal(cwd, &["zsh"], Program::Shell(Shell::new(command, output)))
    }

    /// An agent in a chat telling `story`, listening in the host's chat
    /// folder; a plain scripted agent when the host has none.
    fn chat(
        &mut self,
        cwd: &str,
        command: &str,
        story: crate::chat::Story,
        working: bool,
    ) -> Result<TerminalId, crate::Error> {
        let Some(chats) = self.chats else {
            let agent = Agent::new(
                story.app(),
                story.agent(),
                "",
                story.title(),
                &["Thinking"],
                Ending::Done,
            );
            return self.agent(cwd, command, agent);
        };
        let address = self.world.address();
        let id = sheprd_chat_protocol::EndpointId::random();
        let chat = std::sync::Arc::new(std::sync::Mutex::new(crate::chat::Chat::new(
            &self.world.host,
            &address,
            self.world.journal.clone(),
            story,
            working,
        )));
        crate::chat::listen(
            std::sync::Arc::clone(&chat),
            &sheprd_chat_protocol::endpoint_path(chats, &id),
        )?;
        let mut term = Term::new(&address, cwd, &["sheprd-acp", command], Program::Chat(chat));
        term.labels.insert(
            sheprd_chat_protocol::TOKEN.to_owned(),
            id.as_str().to_owned(),
        );
        self.world.add(term);
        TerminalId::new(address).map_err(|_| crate::Error::Scenario)
    }

    /// A tab named `name` in `workspace` showing `first`, split along `axis`
    /// with `second` when given.
    fn tab(
        &mut self,
        workspace: &str,
        name: &str,
        first: TerminalId,
        split: Option<(Axis, TerminalId)>,
    ) -> Result<(), crate::Error> {
        self.tabs += 1;
        let mut panes = Panes::single(first.clone());
        if let Some((axis, second)) = split {
            panes
                .split(&first, axis, second)
                .map_err(|_| crate::Error::Scenario)?;
        }
        self.spaces.apply(Edit::OpenTab(Tab {
            id: format!("tab-{}", self.tabs),
            workspace_id: workspace.to_owned(),
            title: name.to_owned(),
            name: Some(name.to_owned()),
            names: BTreeMap::new(),
            panes,
            zoomed: None,
        }))?;
        Ok(())
    }
}

/// What a terminal the person starts pretends to run: the agent its
/// command names, else a shell.
pub(crate) fn program_for(argv: &[&str]) -> Program {
    let program = argv.first().copied().unwrap_or_default();
    let base = program.rsplit('/').next().unwrap_or(program);
    let agent = |app, title, model| {
        Program::Agent(Agent::new(
            app,
            title,
            model,
            "Getting started",
            &[
                "Read README.md",
                "Search the codebase",
                "Summarize the project",
            ],
            Ending::Idle,
        ))
    };
    match base {
        "claude" => agent("claude", "Claude Code", "opus"),
        "codex" => agent("codex", "Codex", "gpt-5.5"),
        "opencode" => agent("opencode", "OpenCode", "sonnet"),
        "pi" => agent("pi", "Pi", "kimi-k2"),
        "copilot" => agent("copilot", "Copilot", "gpt-5.5"),
        "cursor-agent" | "cursor" => agent("cursor", "Cursor", "composer"),
        "grok" => agent("grok", "Grok", "grok-5"),
        "qwen" => agent("qwen", "Qwen Code", "qwen3-coder"),
        _ => Program::Shell(Shell::new("", &[])),
    }
}
