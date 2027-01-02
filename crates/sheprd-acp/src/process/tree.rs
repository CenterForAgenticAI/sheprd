//! Ending an agent with every tool it started, for a chat whose time is up.
//! Its process group misses a tool that made its own, as agents' shells do.

use std::{
    collections::{HashMap, HashSet},
    thread,
    time::Instant,
};

use sheprd_client::herdr::processes::{ProcessIdentity, local_processes};

use super::AgentProcess;
use crate::session::{Session, Update};

/// Times the tools are looked for again while new ones turn up.
const MAX_LOOKS: usize = 32;

/// An agent being stopped, with the tools it had when that began: one that
/// exits at once leaves them behind under another parent.
pub(crate) struct Tree {
    process: AgentProcess,
    tools: Vec<(u32, ProcessIdentity)>,
}

impl AgentProcess {
    /// The agent with the tools it has now.
    pub(crate) fn tree(&self) -> Tree {
        Tree {
            process: self.clone(),
            tools: below(vec![self.id()], &local_processes()),
        }
    }
}

impl Tree {
    /// Stops the agent and its tools on a thread of its own, or here if none
    /// can be started.
    pub(crate) fn stop(self) -> Option<thread::JoinHandle<()>> {
        let (process, tools) = (self.process.clone(), self.tools.clone());
        let thread = thread::Builder::new().name("acp-time-up".to_owned());
        match thread.spawn(move || Self { process, tools }.end()) {
            Ok(handle) => Some(handle),
            Err(_) => {
                self.end();
                None
            }
        }
    }

    fn end(mut self) {
        self.freeze();
        self.process.stop();
        // What the agent started while it was ending.
        self.freeze();
        alive(&self.tools, &local_processes()).for_each(|pid| signal(pid, Signal::Kill));
    }

    /// Pauses every tool, looking again until none is new: a shell that runs
    /// on would start its next command between being listed and killed.
    fn freeze(&mut self) {
        let mut paused = 0;
        for _ in 0..MAX_LOOKS {
            let now = local_processes();
            let mut parents: Vec<_> = alive(&self.tools, &now).collect();
            if !self.process.ended() {
                parents.push(self.process.id());
            }
            let known: HashSet<_> = self
                .tools
                .iter()
                .map(|(pid, is)| (*pid, is.started))
                .collect();
            let mut started = below(parents, &now);
            started.retain(|(pid, is)| !known.contains(&(*pid, is.started)));
            self.tools.extend(started);
            if self.tools.len() == paused {
                return;
            }
            alive(&self.tools[paused..], &now).for_each(|pid| signal(pid, Signal::Stop));
            paused = self.tools.len();
        }
    }
}

/// The tree of an agent whose time is up, from before it was told to stop
/// until it is ended.
#[derive(Default)]
pub(crate) struct TimeUp(Option<Tree>);

impl TimeUp {
    /// Ticks `session`, and ends `agent` with its tools once that is due.
    pub(crate) fn tick<R: FnMut(Update)>(
        &mut self,
        session: &mut Session<R>,
        agent: Option<&AgentProcess>,
        now: Instant,
    ) -> Option<thread::JoinHandle<()>> {
        // Before the tick, which tells the agent to stop.
        if session.time_ends(now) {
            self.0 = agent.map(AgentProcess::tree);
        }
        session.tick(now);
        if !session.take_kill() {
            return self.settle(session);
        }
        match self.0.take().or_else(|| agent.map(AgentProcess::tree)) {
            Some(tree) => tree.stop(),
            None => {
                session.nothing_to_kill();
                None
            }
        }
    }

    /// Ends what an agent that left by itself left behind.
    pub(crate) fn settle<R: FnMut(Update)>(
        &mut self,
        session: &Session<R>,
    ) -> Option<thread::JoinHandle<()>> {
        if session.stopping_agent() {
            return None;
        }
        self.0.take()?.stop()
    }
}

/// Those of `tools` that still run, and not as a later process given the
/// same number.
fn alive(
    tools: &[(u32, ProcessIdentity)],
    now: &[(u32, ProcessIdentity)],
) -> impl Iterator<Item = u32> {
    let now: HashMap<_, _> = now.iter().map(|(pid, is)| (*pid, is.started)).collect();
    tools
        .iter()
        .filter(move |(pid, was)| now.get(pid) == Some(&was.started))
        .map(|(pid, _)| *pid)
}

#[derive(Clone, Copy)]
enum Signal {
    Kill,
    Stop,
}

#[cfg(unix)]
fn signal(pid: u32, signal: Signal) {
    use rustix::process::{self, Pid, kill_process};
    let pid = i32::try_from(pid).ok().and_then(Pid::from_raw);
    if let Some(pid) = pid.filter(|pid| !pid.is_init()) {
        let signal = match signal {
            Signal::Kill => process::Signal::KILL,
            Signal::Stop => process::Signal::STOP,
        };
        let _ = kill_process(pid, signal);
    }
}

#[cfg(not(unix))]
fn signal(_: u32, _: Signal) {}

/// What `parents` started, and what that started, without `parents`.
fn below(mut parents: Vec<u32>, all: &[(u32, ProcessIdentity)]) -> Vec<(u32, ProcessIdentity)> {
    let mut children: HashMap<u32, Vec<(u32, ProcessIdentity)>> = HashMap::new();
    for (pid, is) in all {
        children.entry(is.parent).or_default().push((*pid, *is));
    }
    let mut found = Vec::new();
    while let Some(parent) = parents.pop() {
        // Taken out, so that no process is looked below twice.
        for child in children.remove(&parent).unwrap_or_default() {
            parents.push(child.0);
            found.push(child);
        }
    }
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use std::time::Duration;

    #[cfg(target_os = "linux")]
    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn finds_only_what_the_agent_started() {
        let process = |pid, parent| {
            let (group, started) = (pid, u64::from(pid));
            (
                pid,
                ProcessIdentity {
                    parent,
                    group,
                    started,
                },
            )
        };
        let all = [(1, 0), (10, 1), (11, 10), (12, 11), (20, 1)].map(|(pid, up)| process(pid, up));
        let tools = below(vec![10], &all);
        assert_eq!(tools, [process(11, 10), process(12, 11)]);
        // Another process may have got the number of one that ended.
        let mut later = all;
        later[3].1.started = 99;
        assert_eq!(alive(&tools, &later).collect::<Vec<_>>(), [11]);
    }

    /// An agent whose tool is in a group of its own and ignores TERM, which
    /// outlives a plain stop. The agent itself ends when its input does.
    #[cfg(target_os = "linux")]
    fn with_tool(dir: &std::path::Path) -> (super::super::Spawned, rustix::process::Pid) {
        use std::ffi::OsString;
        let script = r#"setsid sh -c 'trap "" TERM; echo $$ > tool.pid; while :; do sleep 0.05; done' & read x"#;
        let args = [OsString::from("-c"), OsString::from(script)];
        let agent = super::super::spawn(&OsString::from("/bin/sh"), &args, &[], dir).unwrap();
        let end = Instant::now() + WAIT;
        loop {
            let text = std::fs::read_to_string(dir.join("tool.pid")).unwrap_or_default();
            if let Ok(pid) = text.trim().parse() {
                return (agent, rustix::process::Pid::from_raw(pid).unwrap());
            }
            assert!(Instant::now() < end, "the tool never started");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(target_os = "linux")]
    fn ends(tool: rustix::process::Pid) {
        let end = Instant::now() + WAIT;
        while rustix::process::test_kill_process(tool).is_ok() {
            assert!(Instant::now() < end, "the tool outlived the time limit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_tool_in_a_group_of_its_own_ends_too() {
        let dir = tempfile::tempdir().unwrap();
        let (agent, tool) = with_tool(dir.path());
        agent.process.tree().stop().unwrap().join().unwrap();
        ends(tool);
    }

    /// A shell that goes from one command to the next all the while.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_tool_that_keeps_starting_others_leaves_none() {
        let dir = tempfile::tempdir().unwrap();
        let (agent, _) = with_tool(dir.path());
        agent.process.tree().stop().unwrap().join().unwrap();
        let here = std::fs::canonicalize(dir.path()).unwrap();
        let end = Instant::now() + WAIT;
        // Every one of them runs in this folder, which no other process does.
        let left = || {
            let all = local_processes().into_iter();
            all.filter(|(pid, _)| {
                std::fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|cwd| cwd == here)
            })
            .count()
        };
        while left() > 0 {
            assert!(Instant::now() < end, "a tool outlived the time limit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Told to stop, the agent may exit before it has to be ended.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_tool_ends_though_its_agent_left_first() {
        let dir = tempfile::tempdir().unwrap();
        let (agent, tool) = with_tool(dir.path());
        let tree = agent.process.tree();
        drop(agent.input);
        agent.process.wait().unwrap();
        assert!(rustix::process::test_kill_process(tool).is_ok());
        tree.stop().unwrap().join().unwrap();
        ends(tool);
    }
}
