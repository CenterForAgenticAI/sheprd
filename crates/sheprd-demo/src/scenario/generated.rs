//! The warrior preset's crowd: projects made from pools of names, tasks, and
//! agents, each with a couple of tabs of agents at different points in
//! their work. Half the agents on the demo's own computer are chats (ACP),
//! the rest run in their terminals (CLI). The same index always makes the
//! same project.

use super::{Builder, scenes};
use crate::{
    chat::{Story, tasks::TASKS},
    script::{Agent, Ending},
};
use sheprd_session::panes::Axis;

type Result = std::result::Result<(), crate::Error>;

/// The extra hosts, after `build-box` and `gpu-sprite`.
pub(super) const FLEET: [&str; 9] = [
    "ci-runner-1",
    "ci-runner-2",
    "staging",
    "gpu-a100",
    "laptop-sam",
    "gpu-h100-1",
    "gpu-h100-2",
    "edge-eu-west",
    "build-arm64",
];

/// Warrior uses the first 5 fleet hosts (8 total). Stress uses all 9 (12 total).
pub(super) const WARRIOR_FLEET: usize = 5;
/// Projects per stress host (~25 agents per host × 12 hosts ≈ 300 agents).
const STRESS_PROJECTS: usize = 5;
const STRESS_AGENTS_PER_PROJECT: usize = 5;

/// Projects the warrior adds to the demo's own computer.
const LOCAL_PROJECTS: usize = 6;
/// Projects on each fleet host.
const FLEET_PROJECTS: usize = 3;

const PROJECTS: [&str; 24] = [
    "billing-svc",
    "search",
    "mobile-app",
    "auth",
    "notifications",
    "analytics",
    "checkout",
    "inventory",
    "recommender",
    "edge-proxy",
    "design-system",
    "cli",
    "sdk-python",
    "sdk-go",
    "docs-portal",
    "status-page",
    "data-lake",
    "feature-flags",
    "onboarding",
    "webhooks",
    "scheduler",
    "media",
    "chat-svc",
    "payments-gw",
];

/// Agents that run in a terminal: the command, the name each reports, its
/// title, and its model.
const CLI_AGENTS: [(&str, &str, &str, &str); 15] = [
    ("claude", "claude", "Claude Code", "sonnet"),
    ("codex", "codex", "Codex", "gpt-5.5"),
    ("opencode", "opencode", "OpenCode", "sonnet"),
    ("pi", "pi", "Pi", "kimi-k2"),
    ("copilot", "copilot", "Copilot", "gpt-5.5"),
    ("cursor-agent", "cursor", "Cursor", "composer"),
    ("grok", "grok", "Grok", "grok-5"),
    ("qwen", "qwen", "Qwen Code", "qwen3-coder"),
    ("kimi", "kimi", "Kimi", "k2"),
    ("droid", "droid", "Droid", "factory"),
    ("devin", "devin", "Devin", "devin"),
    ("kilo", "kilo", "Kilo Code", "kilo"),
    ("letta", "letta", "Letta", "letta"),
    ("hermes", "hermes", "Hermes", "hermes"),
    ("agy", "agy", "Antigravity", "gemini"),
];

/// The names of the projects `first..first + count` makes.
pub(super) fn names(first: usize, count: usize) -> Vec<String> {
    (first..first + count)
        .map(|index| PROJECTS[index % PROJECTS.len()].to_owned())
        .collect()
}

/// The demo's own computer for the warrior: the team's scene, then more
/// projects, half their agents chats.
pub(super) fn command(b: &mut Builder<'_>) -> Result {
    scenes::studio(b)?;
    for index in 0..LOCAL_PROJECTS {
        project(b, index, true)?;
    }
    Ok(())
}

/// Fleet host `host`: its projects, every agent in a terminal.
pub(super) fn fleet(b: &mut Builder<'_>, host: u8) -> Result {
    let first = LOCAL_PROJECTS + usize::from(host) * FLEET_PROJECTS;
    for index in first..first + FLEET_PROJECTS {
        project(b, index, false)?;
    }
    Ok(())
}

/// The projects a fleet host shows.
pub(super) fn fleet_names(host: u8) -> Vec<String> {
    names(
        LOCAL_PROJECTS + usize::from(host) * FLEET_PROJECTS,
        FLEET_PROJECTS,
    )
}

/// The projects the warrior adds to the demo's own computer.
pub(super) fn local_names() -> Vec<String> {
    names(0, LOCAL_PROJECTS)
}

/// Projects on stress host `host_index` (0..12).
pub(super) fn stress_names(host_index: u8) -> Vec<String> {
    names(usize::from(host_index) * STRESS_PROJECTS, STRESS_PROJECTS)
}

/// High-load stress host: 5 projects × 5 agents (25 agents/host, ~300 across
/// 12 hosts), fast pacing (pace = 1) and active streaming on local chats.
pub(super) fn stress(b: &mut Builder<'_>, host_index: u8, seed: u64) -> Result {
    let mut rng = crate::spec::Rng::new(seed ^ (u64::from(host_index) << 16));
    let is_local = host_index == 0;
    let first = usize::from(host_index) * STRESS_PROJECTS;
    for offset in 0..STRESS_PROJECTS {
        let project_index = first + offset;
        let name = &PROJECTS[project_index % PROJECTS.len()];
        let (workspace, cwd) = b.workspace(name)?;
        for slot in 0..STRESS_AGENTS_PER_PROJECT {
            let pick = rng.index(CLI_AGENTS.len() * 4);
            let term = if is_local && slot < 2 {
                let story = Story::Task(u8::try_from((project_index + slot) % 256).unwrap_or(0));
                b.chat(&cwd, story_command(project_index + slot), story, true)?
            } else {
                let mut ag = agent(pick);
                ag.pace = 1;
                b.agent(&cwd, cli(pick).0, ag)?
            };
            b.tab(&workspace, &format!("Agent {}", slot + 1), term, None)?;
        }
    }
    Ok(())
}

/// Populates a custom declarative [`HostSpec`] (from a TOML scenario or
/// `--hosts`/`--agents` override).
pub(super) fn custom(b: &mut Builder<'_>, spec: &crate::spec::HostSpec) -> Result {
    for project in &spec.projects {
        let (workspace, cwd) = b.workspace(&project.name)?;
        for (a_idx, agent_spec) in project.agents.iter().enumerate() {
            let (cmd, app, title, model) = CLI_AGENTS
                .iter()
                .copied()
                .find(|(c, a, t, _)| {
                    a.eq_ignore_ascii_case(&agent_spec.kind)
                        || c.eq_ignore_ascii_case(&agent_spec.kind)
                        || t.eq_ignore_ascii_case(&agent_spec.kind)
                })
                .unwrap_or(CLI_AGENTS[0]);
            let term = if agent_spec.chat && b.chats.is_some() {
                let known = agent_spec.kind.is_empty()
                    || app.eq_ignore_ascii_case(&agent_spec.kind)
                    || cmd.eq_ignore_ascii_case(&agent_spec.kind)
                    || title.eq_ignore_ascii_case(&agent_spec.kind);
                let (custom_app, custom_agent, chat_cmd) = if known {
                    (app.to_owned(), title.to_owned(), cmd)
                } else {
                    (
                        agent_spec.kind.to_ascii_lowercase(),
                        agent_spec.kind.clone(),
                        agent_spec.kind.as_str(),
                    )
                };
                let story = Story::Custom {
                    agent: custom_agent,
                    app: custom_app,
                    title: agent_spec.task.clone(),
                };
                let id = b.chat(
                    &cwd,
                    chat_cmd,
                    story,
                    agent_spec.state == crate::spec::AgentState::Working,
                )?;
                b.world.set_agent_state(id.as_str(), agent_spec.state);
                id
            } else {
                let mut ag = Agent::new(
                    app,
                    title,
                    model,
                    &agent_spec.task,
                    &[
                        "Inspect repository context",
                        "Apply implementation changes",
                        "Verify targeted tests",
                    ],
                    Ending::Done,
                );
                ag.set_state(agent_spec.state);
                b.agent(&cwd, cmd, ag)?
            };
            let label = if a_idx == 0 {
                "Work".to_owned()
            } else {
                format!("Agent {}", a_idx + 1)
            };
            b.tab(&workspace, &label, term, None)?;
        }
    }
    Ok(())
}

/// Generates a deterministic custom [`crate::spec::HostSpec`] list for
/// `--hosts N --agents M --seed S`.
pub(super) fn scaled_hosts(
    host_count: usize,
    total_agents: usize,
    seed: u64,
) -> Vec<crate::spec::HostSpec> {
    let host_count = host_count.clamp(1, 32);
    let total_agents = total_agents.clamp(1, 500);
    let mut rng = crate::spec::Rng::new(seed);
    let mut specs = Vec::with_capacity(host_count);
    let base_per_host = total_agents / host_count;
    let extra = total_agents % host_count;
    for h in 0..host_count {
        let host_name = match h {
            0 => "demo-studio".to_owned(),
            1 => "build-box".to_owned(),
            2 => "gpu-sprite".to_owned(),
            n if n - 3 < FLEET.len() => FLEET[n - 3].to_owned(),
            n => format!("worker-{}", n - 2),
        };
        let count = base_per_host + usize::from(h < extra);
        let proj_count = count.div_ceil(2).clamp(1, 6);
        let mut projects = Vec::with_capacity(proj_count);
        for p in 0..proj_count {
            let proj_name = PROJECTS[(h * 3 + p + rng.index(PROJECTS.len())) % PROJECTS.len()];
            projects.push(crate::spec::ProjectSpec {
                name: format!("{proj_name}-{}", h * 6 + p + 1),
                agents: Vec::new(),
            });
        }
        for a in 0..count {
            let kind = CLI_AGENTS[rng.index(CLI_AGENTS.len())].1.to_owned();
            let task = TASKS[rng.index(TASKS.len())].title.to_owned();
            let state = crate::spec::AgentState::ALL[rng.index(4)];
            let chat = h == 0 && a % 2 == 0;
            projects[a % proj_count]
                .agents
                .push(crate::spec::AgentSpec {
                    kind,
                    task,
                    state,
                    chat,
                });
        }
        specs.push(crate::spec::HostSpec {
            name: host_name,
            projects,
        });
    }
    specs
}

/// Project `index`: a tab with an agent beside a shell, and a tab with a
/// second agent. With `chats`, its first agent is a chat.
fn project(b: &mut Builder<'_>, index: usize, chats: bool) -> Result {
    let name = &PROJECTS[index % PROJECTS.len()];
    let (workspace, cwd) = b.workspace(name)?;
    let first = if chats {
        let story = Story::Task(u8::try_from(index % 256).unwrap_or_default());
        b.chat(&cwd, story_command(index), story, index % 3 != 2)?
    } else {
        b.agent(&cwd, cli(index).0, agent(index))?
    };
    let shell = match index % 4 {
        0 => b.shell(&cwd, "cargo test", &scenes::TEST_RUN)?,
        1 => b.shell(&cwd, "kubectl logs -f deploy/api", &scenes::LOG_TAIL)?,
        2 => b.shell(&cwd, "pytest -x", &scenes::PYTEST_FAIL)?,
        _ => b.shell(&cwd, "pnpm dev", &scenes::DOCS_SERVER)?,
    };
    b.tab(&workspace, "Work", first, Some((Axis::Row, shell)))?;
    let second = b.agent(&cwd, cli(index + 7).0, agent(index + 7))?;
    b.tab(&workspace, "Review", second, None)
}

fn story_command(index: usize) -> &'static str {
    TASKS[index % TASKS.len()].app
}

fn cli(index: usize) -> (&'static str, &'static str, &'static str, &'static str) {
    CLI_AGENTS[index % CLI_AGENTS.len()]
}

/// A terminal agent for `index`: a task from the pool, steps in that
/// task's file, and an ending and a starting point that vary with it.
fn agent(index: usize) -> Agent {
    let (_, app, title, model) = cli(index);
    let task = &TASKS[(index * 5 + 3) % TASKS.len()];
    let ending = [Ending::Done, Ending::Permission, Ending::Idle][index % 3];
    let agent = Agent::new(
        app,
        title,
        model,
        task.title,
        &[
            "Read the code involved",
            "Search for callers",
            "Edit the change in",
            "Run the tests",
            "Fix a failing case",
            "Run the tests again",
        ],
        ending,
    );
    if index % 4 == 3 {
        agent.ended()
    } else {
        agent.at(index % 5, 6 + (index % 5) as u32)
    }
}
