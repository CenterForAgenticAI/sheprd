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
pub(super) const FLEET: [&str; 5] = [
    "ci-runner-1",
    "ci-runner-2",
    "staging",
    "gpu-a100",
    "laptop-sam",
];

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
