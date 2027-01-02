//! Which of a pane's foreground processes run a given agent.

use super::snapshot::{Process, ProcessInfo};
use sheprd_chat_protocol::Agent;

mod identity;
pub use identity::{
    ProcessIdentity, descends_from, local_foreground_group, local_identity, local_processes,
};

/// The most processes matching an agent that are worth telling apart: past
/// these the pane runs something no single session explains.
const MAX_MATCHING_PROCESSES: usize = 16;

/// The foreground processes running `agent`, unless there are more than
/// [`MAX_MATCHING_PROCESSES`] to verify.
pub fn agent_processes(agent: Agent, info: &ProcessInfo) -> Option<Vec<&Process>> {
    matching_processes(info, |process| is_agent(agent, &process.argv))
}

/// Processes whose launch is sufficiently known for read-only observation.
/// Conversion still uses [`agent_processes`] because it must retain flags.
pub fn observed_processes(agent: Agent, info: &ProcessInfo) -> Option<Vec<&Process>> {
    matching_processes(info, |process| observed_args(agent, process).is_some())
}

fn matching_processes(
    info: &ProcessInfo,
    matches: impl Fn(&Process) -> bool,
) -> Option<Vec<&Process>> {
    let matching: Vec<_> = info
        .foreground_processes
        .iter()
        .filter(|process| matches(process))
        .take(MAX_MATCHING_PROCESSES + 1)
        .collect();
    (matching.len() <= MAX_MATCHING_PROCESSES).then_some(matching)
}

/// The program an argument vector runs, without its directory.
pub fn program(argv: &[String]) -> Option<&str> {
    argv.first()?.rsplit('/').next()
}

/// Whether `name`, a program without its directory, is `agent`'s own. npm
/// ships Claude Code's binary as `claude.exe` on every platform, which a
/// launcher can run by that name.
fn names_agent(agent: Agent, name: &str) -> bool {
    name.strip_suffix(".exe").unwrap_or(name) == agent.name()
}

/// Whether Herdr names `process` as `agent` without its arguments.
fn is_name_only(agent: Agent, process: &Process) -> bool {
    process.argv.is_empty()
        && process
            .name
            .as_deref()
            .is_some_and(|name| names_agent(agent, name))
}

/// Whether `agent` is in the foreground but Herdr reports no arguments for
/// it, as on WSL: it runs, yet nothing that needs its flags can be decided.
pub fn arguments_withheld(agent: Agent, info: &ProcessInfo) -> bool {
    info.foreground_processes
        .iter()
        .any(|process| is_name_only(agent, process))
}

/// Whether `argv` runs `agent` itself, directly or as a Node or Bun script,
/// rather than naming it as an argument to some other program.
pub fn is_agent(agent: Agent, argv: &[String]) -> bool {
    agent_args(agent, argv).is_some()
}

/// The arguments given to `agent` when `argv` runs it, natively or through
/// one of the Node or Bun launchers [`is_agent`] knows.
pub fn agent_args(agent: Agent, argv: &[String]) -> Option<&[String]> {
    let program = program(argv)?;
    if names_agent(agent, program) {
        return Some(&argv[1..]);
    }
    if !matches!(program, "node" | "nodejs" | "bun") {
        return None;
    }
    let script = argv.get(1)?;
    let matches = match agent {
        Agent::Claude => {
            script.ends_with("/@anthropic-ai/claude-code/cli.js") || script.ends_with("/claude")
        }
        Agent::Codex => {
            script.ends_with("/@openai/codex/bin/codex.js") || script.ends_with("/codex")
        }
        _ => false,
    };
    matches.then_some(&argv[2..])
}

/// Arguments sufficient to check an observed launch. Herdr omits argv for
/// known agents on WSL to avoid a potentially blocking cmdline read. Only
/// Claude can use its exact process name instead: its observation policy
/// does not inspect launch flags. Codex must retain its resume checks.
/// Present argv always takes precedence, even when it conflicts with name.
pub fn observed_args(agent: Agent, process: &Process) -> Option<&[String]> {
    if agent == Agent::Claude && is_name_only(agent, process) {
        return Some(&[]);
    }
    agent_args(agent, &process.argv)
}

/// The one process running `agent` in a pane, among the matches
/// [`observed_processes`] finds, all in the foreground group. npm launchers
/// remain in the foreground alongside their native child: that child is
/// picked only when every other match is a verified launcher ancestor.
/// `identity` gives each process's parent, group and birth on its host.
pub fn agent_pid(
    agent: Agent,
    info: &ProcessInfo,
    identity: impl Fn(u32) -> Option<ProcessIdentity>,
) -> Option<u32> {
    let group = info.foreground_process_group_id?;
    let matching = observed_processes(agent, info)?;
    if matching.is_empty()
        || matching
            .iter()
            .any(|process| identity(process.pid).is_none_or(|stat| stat.group != group))
    {
        return None;
    }
    if matching.len() == 1 {
        return Some(matching[0].pid);
    }
    let mut native = matching.iter().filter(|process| {
        is_name_only(agent, process)
            || program(&process.argv).is_some_and(|name| names_agent(agent, name))
    });
    let pid = native.next()?.pid;
    if native.next().is_some() {
        return None;
    }
    for wrapper in matching.iter().filter(|process| process.pid != pid) {
        let mut child = pid;
        let ancestor = (0..matching.len()).any(|_| {
            let Some(stat) = identity(child) else {
                return false;
            };
            let Some(parent) = identity(stat.parent) else {
                return false;
            };
            if parent.started > stat.started
                || parent.group != group
                || !matching.iter().any(|process| process.pid == stat.parent)
            {
                return false;
            }
            child = stat.parent;
            child == wrapper.pid
        });
        if !ancestor {
            return None;
        }
    }
    Some(pid)
}

#[cfg(test)]
mod tests;
