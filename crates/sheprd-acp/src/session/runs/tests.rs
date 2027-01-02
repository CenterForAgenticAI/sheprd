#![allow(clippy::unwrap_used)]

use super::*;
use crate::session::{
    ConnId, Input,
    tests::{Harness, config, harness_with},
};
use sheprd_chat_protocol::{Command, CommandId};

fn harness() -> Harness {
    let mut config = config();
    config.cwd = std::env::temp_dir();
    harness_with(config)
}

fn run(harness: &mut Harness, line: &str) {
    harness.input(Input::Command {
        command: Command::RunCommand {
            line: line.to_owned(),
        },
        conn: ConnId(1),
        id: CommandId::random(),
    });
}

fn tools(harness: &Harness) -> Vec<Tool> {
    let entries = &harness.transcript().entries;
    let tool = |entry: &Entry| match &entry.kind {
        EntryKind::Tool(tool) => Some(tool.clone()),
        _ => None,
    };
    entries.iter().filter_map(tool).collect()
}

/// Ticks until every command ended.
fn settle(harness: &mut Harness) {
    let limit = Instant::now() + Duration::from_secs(20);
    while let Some(at) = harness.session.runs.deadline() {
        assert!(Instant::now() < limit, "a command never ended");
        thread::sleep(at.saturating_duration_since(Instant::now()));
        harness.session.tick(Instant::now());
    }
}

fn text(tool: &Tool) -> &str {
    match tool.content.as_slice() {
        [ToolContent::Text { text }] => text,
        [] => "",
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_command_runs_without_the_agent_and_shows_what_it_wrote() {
    let mut harness = harness();
    assert!(harness.transcript().runs_private_commands());
    run(&mut harness, "echo out; echo err >&2");
    assert_eq!(tools(&harness)[0].status, ToolStatus::InProgress);
    settle(&mut harness);
    let shown = tools(&harness);
    assert_eq!(shown.len(), 1);
    assert!(shown[0].is_user_command());
    assert_eq!(shown[0].title, "`echo out; echo err >&2`");
    assert_eq!(shown[0].status, ToolStatus::Completed);
    assert_eq!(text(&shown[0]), "out\nerr");
    assert!(harness.sent().is_empty(), "the agent heard of it");
}

#[test]
fn a_command_finds_sheprd_after_the_persons_own_path() {
    let path = |sheprd: &str| path_with(Some("/bin:/usr/bin".into()), Some(Path::new(sheprd)));
    assert_eq!(
        path("/opt/app/sheprd").as_deref(),
        Some("/bin:/usr/bin:/opt/app")
    );
    assert_eq!(path("/usr/bin/sheprd"), None);
    assert_eq!(path("sheprd"), None);
}

#[test]
fn a_failure_says_its_exit_code_after_the_output() {
    let mut harness = harness();
    run(&mut harness, "echo not mergeable; exit 3");
    settle(&mut harness);
    let shown = tools(&harness);
    assert_eq!(shown[0].status, ToolStatus::Failed);
    assert_eq!(text(&shown[0]), "not mergeable\nExit code 3");
}

#[test]
fn a_command_that_asks_reads_the_end_of_its_input() {
    let mut harness = harness();
    run(&mut harness, "read answer || echo nobody");
    settle(&mut harness);
    assert_eq!(text(&tools(&harness)[0]), "nobody");
}

#[test]
fn hidden_text_and_too_many_commands_are_refused() {
    let mut harness = harness();
    run(&mut harness, "ls \u{202e}x");
    assert!(tools(&harness).is_empty());
    for _ in 0..=MAX_RUNS {
        run(&mut harness, "sleep 0.3");
    }
    assert_eq!(tools(&harness).len(), MAX_RUNS);
    settle(&mut harness);
}

#[test]
fn a_command_past_its_time_is_stopped() {
    let mut harness = harness();
    run(&mut harness, "sleep 60");
    let late = Instant::now() + TIME_LIMIT + SHOW;
    harness.session.tick(late);
    let shown = tools(&harness);
    assert_eq!(shown[0].status, ToolStatus::Failed);
    assert_eq!(text(&shown[0]), "Stopped after 30 minutes");
    assert!(harness.session.runs.deadline().is_none());
}

#[test]
fn long_output_keeps_its_end() {
    let mut output = Output::default();
    output.push(&b"first line\n".repeat(MAX_OUTPUT / 8));
    output.push(b"last\n");
    let text = output.text();
    assert!(text.starts_with("…\nfirst line\n"));
    assert!(text.ends_with("\nlast"));
    assert!(output.bytes.len() <= MAX_OUTPUT);
}

#[test]
fn command_validation_preserves_shell_whitespace_and_rejects_newlines() {
    let mut harness = harness();
    for line in ["\necho hidden", "echo hidden\n", "echo hidden\r"] {
        assert_eq!(
            harness.session.run_command(line),
            Err(Rejection::InvalidCommand)
        );
    }
    let line = r"printf '<%s>' x\ ";
    run(&mut harness, line);
    settle(&mut harness);
    let shown = tools(&harness);
    assert_eq!(shown[0].title, format!("`{line}`"));
    assert_eq!(text(&shown[0]), "<x >");
}
