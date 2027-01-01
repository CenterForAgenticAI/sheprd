//! Ending an agent with every tool it started, for a chat whose time is up.
//! Its process group misses a tool that made its own, as agents' shells do.

use std::{process::Stdio, thread};

use super::AgentProcess;

/// Processes looked through at most.
const MAX: usize = 65_536;

/// A process, told from a later one that got its number by its start.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    pid: i32,
    parent: i32,
    started: String,
}

impl AgentProcess {
    /// Stops the agent and its tools on a thread of its own, or here if none
    /// can be started.
    pub(crate) fn stop_tree(&self) -> Option<thread::JoinHandle<()>> {
        let process = self.clone();
        let thread = thread::Builder::new().name("acp-time-up".to_owned());
        match thread.spawn(move || process.end_tree()) {
            Ok(handle) => Some(handle),
            Err(_) => {
                self.end_tree();
                None
            }
        }
    }

    fn end_tree(&self) {
        // Listed first: once the agent is gone, its tools have another parent.
        let tools = i32::try_from(self.id()).map_or_else(|_| Vec::new(), |id| below(id, &list()));
        self.stop();
        if tools.is_empty() {
            return;
        }
        let left = list();
        for tool in tools {
            if left
                .iter()
                .any(|now| now.pid == tool.pid && now.started == tool.started)
            {
                kill(tool.pid);
            }
        }
    }
}

#[cfg(unix)]
fn kill(pid: i32) {
    use rustix::process::{Pid, Signal, kill_process};
    if let Some(pid) = Pid::from_raw(pid).filter(|pid| !pid.is_init()) {
        let _ = kill_process(pid, Signal::KILL);
    }
}

#[cfg(not(unix))]
fn kill(_: i32) {}

/// Every process here; none where `ps` cannot say, which leaves the group.
fn list() -> Vec<Entry> {
    if cfg!(not(unix)) {
        return Vec::new();
    }
    let output = sheprd_client::new_command("ps")
        .args(["-A", "-o", "pid=,ppid=,lstart="])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().take(MAX).filter_map(entry).collect()
}

fn entry(line: &str) -> Option<Entry> {
    let mut words = line.split_whitespace();
    Some(Entry {
        pid: words.next()?.parse().ok()?,
        parent: words.next()?.parse().ok()?,
        started: words.collect::<Vec<_>>().join(" "),
    })
}

/// What `root` started, and what that started.
fn below(root: i32, all: &[Entry]) -> Vec<Entry> {
    let mut found: Vec<Entry> = Vec::new();
    let mut parents = vec![root];
    while let Some(parent) = parents.pop() {
        for child in all.iter().filter(|entry| entry.parent == parent) {
            if child.pid != root && !found.iter().any(|known| known.pid == child.pid) {
                parents.push(child.pid);
                found.push(child.clone());
            }
        }
    }
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_what_the_agent_started() {
        let all: Vec<_> = [
            "  1 0 Wed Dec 30 10:00:00 2026",
            " 10 1 Wed Dec 30 10:00:01 2026",
            " 11 10 Wed Dec 30 10:00:02 2026",
            " 12 11 Wed Dec 30 10:00:03 2026",
            " 20 1 Wed Dec 30 10:00:04 2026",
            "junk",
        ]
        .into_iter()
        .filter_map(entry)
        .collect();
        assert_eq!(all.len(), 5);
        assert_eq!(all[1].started, "Wed Dec 30 10:00:01 2026");
        let mut found: Vec<_> = below(10, &all).iter().map(|tool| tool.pid).collect();
        found.sort_unstable();
        assert_eq!(found, [11, 12]);
    }

    /// A tool in a group of its own, ignoring TERM, outlives a plain stop.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_tool_in_a_group_of_its_own_ends_too() {
        use std::{
            ffi::OsString,
            time::{Duration, Instant},
        };
        let dir = tempfile::tempdir().unwrap();
        let script = r#"setsid sh -c 'trap "" TERM; echo $$ > tool.pid; while :; do sleep 0.05; done' & wait"#;
        let spawned = super::super::spawn(
            &OsString::from("/bin/sh"),
            &[OsString::from("-c"), OsString::from(script)],
            &[],
            dir.path(),
        )
        .unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        let tool = loop {
            let text = std::fs::read_to_string(dir.path().join("tool.pid")).unwrap_or_default();
            if let Ok(pid) = text.trim().parse::<i32>() {
                break rustix::process::Pid::from_raw(pid).unwrap();
            }
            assert!(Instant::now() < end, "the tool never started");
            thread::sleep(Duration::from_millis(20));
        };
        spawned.process.stop_tree().unwrap().join().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while rustix::process::test_kill_process(tool).is_ok() {
            assert!(Instant::now() < end, "the tool outlived the time limit");
            thread::sleep(Duration::from_millis(20));
        }
    }
}
