#![allow(clippy::unwrap_used)]

use std::{
    io::{BufRead as _, BufReader},
    process::{Child, Stdio},
};

use super::*;

/// A shell that says its process id, or that of what it started, and waits.
fn shell(script: &str, chat: &str) -> (Child, u32) {
    let mut child = sheprd_client::new_command("/bin/sh")
        .args(["-c", script])
        .env(sheprd_chat_protocol::AGENT_CHAT_ENV, chat)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    (child, line.trim().parse().unwrap())
}

#[test]
fn what_the_program_started_is_the_agents_side() {
    let program = std::process::id();
    let (mut tool, pid) = shell("sh -c 'echo $$; read x' & wait", "");
    assert_eq!(of_process(pid, program, "chat"), Speaker::Agent);
    // Nothing above the program, nor beside it, is.
    let above = local_identity(program).unwrap().parent;
    assert_eq!(of_process(above, program, "chat"), Speaker::Client);
    assert_eq!(of_process(program, pid, "chat"), Speaker::Client);
    tool.kill().unwrap();
    tool.wait().unwrap();
    // One that did not stay says nothing for the person.
    assert_eq!(of_process(tool.id(), program, "chat"), Speaker::Agent);
}

/// A tool that left the agent's tree still has the chat's address.
#[cfg(target_os = "linux")]
#[test]
fn a_detached_tool_is_known_by_its_environment() {
    let (mut tool, pid) = shell("echo $$; read x", "chat");
    // As if this process were no ancestor of it.
    let elsewhere = tool.id();
    assert_eq!(of_process(pid, u32::MAX, "chat"), Speaker::Client);
    assert!(knows(elsewhere, "chat"));
    assert!(!knows(elsewhere, "cha"));
    assert!(!knows(elsewhere, "another"));
    tool.kill().unwrap();
    tool.wait().unwrap();
}
