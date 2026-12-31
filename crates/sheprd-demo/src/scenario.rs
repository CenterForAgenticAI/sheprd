//! The made-up world a demo opens on: projects, their workspaces and tabs,
//! and the agents and shells at work in them, one scene for each demo host.
//! Every name is invented.

mod generated;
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

/// How much a demo shows: from a first look to a crowd.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// One computer, two projects, an agent in a chat and one in a terminal.
    Starter,
    /// Three hosts and seven projects, chats and terminal agents of eight
    /// kinds.
    #[default]
    Team,
    /// Eight hosts, dozens of projects and agents.
    Warrior,
    /// Twelve hosts, ~300 agents, fast streaming and status churn.
    Stress,
}

/// The result of resolving [`crate::spec::LaunchOptions`]: the scenes to run,
/// the effective launch options (with scenario `seed` and `tps` defaults
/// applied when not explicitly overridden), and whether primary PR checks
/// should fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub scenes: Vec<Scene>,
    pub options: crate::spec::LaunchOptions,
    pub failing_pr_checks: bool,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Starter, Self::Team, Self::Warrior, Self::Stress];

    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Starter => "starter",
            Self::Team => "team",
            Self::Warrior => "warrior",
            Self::Stress => "stress",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.name() == name)
    }

    /// Its hosts' scenes, the demo's own computer first.
    pub fn scenes(self) -> Vec<Scene> {
        match self {
            Self::Starter => vec![Scene::Starter],
            Self::Team => vec![Scene::Studio, Scene::BuildBox, Scene::Sprite],
            Self::Warrior => [Scene::Command, Scene::BuildBox, Scene::Sprite]
                .into_iter()
                .chain((0..generated::WARRIOR_FLEET).map(|host| Scene::Fleet(host as u8)))
                .collect(),
            Self::Stress => (0..12u8).map(Scene::Stress).collect(),
        }
    }

    /// Resolves scenes, effective launch options (applying scenario `seed` and
    /// `tps` defaults when not explicitly overridden), and `failing_pr_checks`
    /// for full [`crate::spec::LaunchOptions`].
    pub fn resolve(options: &crate::spec::LaunchOptions) -> Result<Resolved, crate::Error> {
        let mut effective = options.clone();
        if let Some(name) = &options.scenario {
            if let Some(preset) = Self::parse(name) {
                effective.preset = preset;
                return Ok(Resolved {
                    scenes: preset.scenes(),
                    options: effective,
                    failing_pr_checks: false,
                });
            }
            if let Some(file) = crate::spec::ScenarioFile::load(name)? {
                file.validate()?;
                if effective.tps.is_none()
                    && let Some(tps) = file.tps
                {
                    effective.tps = Some(tps);
                }
                if !effective.seed_explicit
                    && let Some(seed) = file.seed
                {
                    effective.seed = seed;
                }
                let scenes = file
                    .hosts
                    .into_iter()
                    .map(|spec| Scene::Custom(Box::new(spec)))
                    .collect();
                return Ok(Resolved {
                    scenes,
                    options: effective,
                    failing_pr_checks: file.failing_pr_checks,
                });
            }
        }
        if options.hosts.is_some() || options.agents.is_some() {
            let hosts = options
                .hosts
                .unwrap_or_else(|| options.preset.scenes().len());
            let agents = options.agents.unwrap_or(hosts * 4);
            let specs = generated::scaled_hosts(hosts, agents, options.seed);
            let scenes = specs
                .into_iter()
                .map(|spec| Scene::Custom(Box::new(spec)))
                .collect();
            return Ok(Resolved {
                scenes,
                options: effective,
                failing_pr_checks: false,
            });
        }
        Ok(Resolved {
            scenes: options.preset.scenes(),
            options: effective,
            failing_pr_checks: false,
        })
    }
}

/// What a demo host opens with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scene {
    /// The starter's computer: two projects and two agents.
    Starter,
    /// The demo's own computer: a web product's API, front end, and
    /// infrastructure.
    Studio,
    /// The warrior's own computer: the studio and many more projects.
    Command,
    /// A Linux build machine: a training pipeline and its data jobs.
    BuildBox,
    /// A cloud sandbox: a landing page and the docs site.
    Sprite,
    /// One of the warrior's other hosts, by its index.
    Fleet(u8),
    /// One of the stress preset's 12 hosts (0 = `demo-studio`).
    Stress(u8),
    /// A declarative host loaded from a TOML scenario or `--hosts`/`--agents`.
    Custom(Box<crate::spec::HostSpec>),
}

impl Scene {
    /// The projects it shows, as folders under the host's `projects`.
    pub fn projects(&self) -> Vec<String> {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        match self {
            Self::Starter => names(&["acme-api", "acme-web"]),
            Self::Studio => names(&["acme-api", "acme-web", "infra"]),
            Self::Command => {
                let mut all: Vec<String> = names(&["acme-api", "acme-web", "infra"]);
                all.extend(generated::local_names());
                all
            }
            Self::BuildBox => names(&["ml-pipeline", "data-etl"]),
            Self::Sprite => names(&["landing-page", "docs-site"]),
            Self::Fleet(host) => generated::fleet_names(*host),
            Self::Stress(host) => generated::stress_names(*host),
            Self::Custom(spec) => spec.projects.iter().map(|p| p.name.clone()).collect(),
        }
    }

    /// The host's name.
    pub fn host(&self) -> &str {
        match self {
            Self::Starter | Self::Studio | Self::Command | Self::Stress(0) => "demo-studio",
            Self::BuildBox | Self::Stress(1) => "build-box",
            Self::Sprite | Self::Stress(2) => "gpu-sprite",
            Self::Fleet(host) => generated::FLEET[usize::from(*host) % generated::FLEET.len()],
            Self::Stress(host) => {
                generated::FLEET[usize::from(host.saturating_sub(3)) % generated::FLEET.len()]
            }
            Self::Custom(spec) => &spec.name,
        }
    }
}

/// Fills `world` with `scene`, its projects under `projects`.
pub(crate) fn populate(
    world: &mut World,
    scene: &Scene,
    projects: &Path,
    chats: Option<&Path>,
    seed: u64,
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
        Scene::Starter => scenes::starter(&mut builder)?,
        Scene::Studio => scenes::studio(&mut builder)?,
        Scene::Command => generated::command(&mut builder)?,
        Scene::BuildBox => scenes::build_box(&mut builder)?,
        Scene::Sprite => scenes::sprite(&mut builder)?,
        Scene::Fleet(host) => generated::fleet(&mut builder, *host)?,
        Scene::Stress(host) => generated::stress(&mut builder, *host, seed)?,
        Scene::Custom(spec) => generated::custom(&mut builder, spec)?,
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
            titled: false,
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
