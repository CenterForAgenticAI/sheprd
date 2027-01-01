use super::*;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn session(agent: &str, kind: SessionKind, value: &str) -> AgentSession {
    AgentSession {
        agent: agent.into(),
        kind,
        source: format!("herdr:{agent}"),
        value: value.into(),
    }
}

#[test]
fn resume_commands_match_each_agent() {
    let flags = strings(&["--model", "x"]);
    assert_eq!(
        AgentKind::Claude.resume_argv("id", &flags),
        strings(&["claude", "--resume", "id", "--model", "x"])
    );
    assert_eq!(
        AgentKind::Codex.resume_argv("id", &[]),
        strings(&["codex", "resume", "id"])
    );
    assert_eq!(
        AgentKind::Opencode.resume_argv("ses_1", &[]),
        strings(&["opencode", "--session", "ses_1"])
    );
    assert_eq!(
        AgentKind::Pi.resume_argv("/h/s.jsonl", &[]),
        strings(&["pi", "--session", "/h/s.jsonl"])
    );
    assert_eq!(
        AgentKind::Omp.resume_argv("/h/s.jsonl", &[]),
        strings(&["omp", "--resume=/h/s.jsonl"])
    );
}

#[test]
fn resume_commands_match_herdr_for_every_agent() {
    // Herdr's `agent_resume::plan`, agent by agent.
    for (agent, reference, argv) in [
        ("copilot", "c-1", &["copilot", "--resume=c-1"][..]),
        ("devin", "d-1", &["devin", "--resume", "d-1"]),
        ("droid", "d-1", &["droid", "--resume", "d-1"]),
        ("kimi", "k-1", &["kimi", "--session", "k-1"]),
        ("mastracode", "m-1", &["mastracode", "--thread", "m-1"]),
        ("hermes", "h-1", &["hermes", "--resume", "h-1"]),
        ("qodercli", "q-1", &["qodercli", "--resume", "q-1"]),
        ("qwen", "q-1", &["qwen", "--resume", "q-1"]),
        ("kilo", "k-1", &["kilo", "--session", "k-1"]),
        ("cursor", "c-1", &["cursor-agent", "--resume", "c-1"]),
        ("agy", "a-1", &["agy", "--conversation", "a-1"]),
        ("grok", "g-1", &["grok", "--resume", "g-1"]),
        ("letta", "conv-1", &["letta", "--conversation", "conv-1"]),
        (
            "letta",
            "default:agent-1",
            &["letta", "--conversation", "default", "--agent", "agent-1"],
        ),
    ] {
        let kind = AgentKind::parse(agent).unwrap();
        assert_eq!(kind.name(), agent);
        assert_eq!(kind.resume_argv(reference, &[]), strings(argv), "{agent}");
    }
    assert_eq!(AgentKind::parse("cursor-agent"), None);
    assert_eq!(AgentKind::parse("antigravity_cli"), None);
}

#[test]
fn sessions_are_accepted_only_from_herdr_with_safe_references() {
    let accepts = |agent: &str, source: &str, kind: SessionKind, value: &str| {
        let mut reported = session(agent, kind, value);
        reported.source = source.into();
        AgentKind::parse(agent).unwrap().accepts(&reported)
    };
    assert!(accepts(
        "agy",
        "herdr:antigravity_cli",
        SessionKind::Id,
        "a"
    ));
    assert!(!accepts("agy", "herdr:agy", SessionKind::Id, "a"));
    assert!(accepts("cursor", "herdr:cursor", SessionKind::Id, "a"));
    assert!(accepts(
        "letta",
        "herdr:letta",
        SessionKind::Id,
        "default:agent-1"
    ));
    assert!(!accepts(
        "letta",
        "herdr:letta",
        SessionKind::Id,
        "default:"
    ));
    assert!(!accepts("copilot", "herdr:copilot", SessionKind::Id, ""));
    assert!(!accepts(
        "copilot",
        "herdr:copilot",
        SessionKind::Id,
        "--yolo"
    ));
    assert!(!accepts(
        "copilot",
        "herdr:copilot",
        SessionKind::Id,
        "a\nb"
    ));
    assert!(accepts(
        "copilot",
        "herdr:copilot",
        SessionKind::Id,
        &"a".repeat(512)
    ));
    assert!(!accepts(
        "copilot",
        "herdr:copilot",
        SessionKind::Id,
        &"a".repeat(513)
    ));
    // Only pi and omp report session files, and only absolute ones.
    assert!(!accepts(
        "copilot",
        "herdr:copilot",
        SessionKind::Path,
        "/s"
    ));
    assert!(accepts("omp", "herdr:omp", SessionKind::Path, "/h/s.jsonl"));
    assert!(!accepts("omp", "herdr:omp", SessionKind::Path, "s.jsonl"));
    assert!(accepts("pi", "herdr:pi", SessionKind::Id, "01a0"));
}

#[test]
fn copilot_flags_keep_their_values() {
    assert_eq!(
        AgentKind::Copilot.kept_flags(&strings(&[
            "copilot",
            "--model",
            "gpt-5",
            "--allow-tool",
            "shell(git)",
            "write",
            "--alt-screen",
            "off",
            "--resume",
            "old",
            "--share=/tmp/s.md",
            "-i",
            "fix it",
            "--log-dir",
            "/tmp/l",
            "--continue",
            "--yolo",
        ])),
        strings(&[
            "--model",
            "gpt-5",
            "--allow-tool",
            "shell(git)",
            "write",
            "--alt-screen",
            "off",
            "--yolo"
        ])
    );
    // Flags of agents whose options are unknown are never replayed.
    assert!(
        AgentKind::Letta
            .kept_flags(&strings(&["letta", "--agent", "a", "--yolo"]))
            .is_empty()
    );
}

#[test]
fn kept_flags_drop_sessions_positionals_and_directories() {
    assert_eq!(
        AgentKind::Codex.kept_flags(&strings(&[
            "codex",
            "-C",
            "/src",
            "--cd=/src",
            "-m",
            "o3",
            "resume",
            "--yolo",
            "hi"
        ])),
        strings(&["-m", "o3", "--yolo"])
    );
    assert_eq!(
        AgentKind::Opencode.kept_flags(&strings(&[
            "opencode",
            "/src",
            "--session",
            "s",
            "-c",
            "--model=a/b"
        ])),
        strings(&["--model=a/b"])
    );
    assert!(
        AgentKind::Claude
            .kept_flags(&strings(&["claude", "--model"]))
            .is_empty()
    );
}

#[test]
fn claude_keeps_every_value_of_its_list_flags() {
    let argv = strings(&[
        "claude",
        "--disallowedTools",
        "Bash",
        "Write",
        "--tools",
        "Read",
        "Grep",
        "--add-dir",
        "/a",
        "/b",
        "--model",
        "opus",
    ]);
    assert_eq!(AgentKind::Claude.kept_flags(&argv), argv[1..]);
}

#[test]
fn claude_keeps_the_value_of_each_flag_that_takes_one() {
    // A TestFlight report: these came back without their values, and Claude
    // refused to start.
    let argv = strings(&[
        "claude",
        "--autocompact",
        "200k",
        "-n",
        "dedale",
        "--append-system-prompt-file",
        "/notes/prompt.md",
    ]);
    assert_eq!(AgentKind::Claude.kept_flags(&argv), argv[1..]);

    for flag in [
        "--agents",
        "--debug-file",
        "--name",
        "--permission-prompts",
        "--plugin-dir",
        "--plugin-url",
        "--remote-control-session-name-prefix",
        "--setting-sources",
        "--system-prompt-file",
        "--system-prompt-snapshot",
        "--debug",
        "--prompt-suggestions",
        "--remote-control",
    ] {
        let argv = strings(&["claude", flag, "value", "--verbose", "a prompt"]);
        assert_eq!(AgentKind::Claude.kept_flags(&argv), argv[1..4], "{flag}");
    }
}

#[test]
fn claude_flags_without_a_value_leave_the_next_flag_alone() {
    for flag in ["--debug", "--prompt-suggestions", "--remote-control"] {
        let argv = strings(&["claude", flag, "--model", "opus"]);
        assert_eq!(AgentKind::Claude.kept_flags(&argv), argv[1..], "{flag}");
    }
    // Dropped themselves, as the resume names the session.
    for flag in ["--resume", "-r", "--fork-session", "--worktree", "--bg"] {
        let argv = strings(&["claude", flag, "--model", "opus"]);
        assert_eq!(AgentKind::Claude.kept_flags(&argv), argv[2..], "{flag}");
    }
}

#[test]
fn claude_drops_values_of_flags_the_resume_replaces() {
    for flag in [
        "--resume",
        "--session-id",
        "--worktree",
        "--from-pr",
        "--output-format",
    ] {
        let argv = strings(&["claude", flag, "value", "--model", "opus"]);
        assert_eq!(AgentKind::Claude.kept_flags(&argv), argv[3..], "{flag}");
    }
}

#[test]
fn every_kind_is_listed_once_and_parses_back() {
    for (index, kind) in AgentKind::ALL.iter().enumerate() {
        assert_eq!(AgentKind::parse(kind.name()), Some(*kind));
        assert!(!AgentKind::ALL[..index].contains(kind), "{kind:?}");
    }
}

#[test]
fn pi_family_builds_are_detected_past_wrappers() {
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["pi-bolt", "--model", "m"])),
        Some(PiProgram::PiBolt)
    );
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["/usr/local/bin/pi-bolt.js"])),
        Some(PiProgram::PiBolt)
    );
    // A wrapper (`npx`, an interpreter) holds the real program as its next
    // argument; a flag there is not one.
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["npx", "pi-bolt"])),
        Some(PiProgram::PiBolt)
    );
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["node", "/x/pig.js"])),
        Some(PiProgram::Pig)
    );
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["node", "--no-warnings", "/x/pig.js"])),
        Some(PiProgram::Pig)
    );
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["sh", "-c", "pi-bolt"])),
        None
    );
    // pi itself never scans past its own name for a prompt merely named
    // like a build; it runs as pi.
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["pi", "--session", "/h/s.jsonl"])),
        Some(PiProgram::Pi)
    );
    assert_eq!(
        AgentKind::Pi.pi_program(&strings(&["pi", "pig"])),
        Some(PiProgram::Pi)
    );
    // Other agents have no pi program.
    assert_eq!(AgentKind::Claude.pi_program(&strings(&["pi-bolt"])), None);
}

#[test]
fn run_program_resolves_the_build_or_the_stock_program() {
    assert_eq!(
        AgentKind::Pi.run_program(&strings(&["pi-bolt"])),
        Program::Pi(PiProgram::PiBolt)
    );
    assert_eq!(
        AgentKind::Pi.run_program(&strings(&["pig"])),
        Program::Pi(PiProgram::Pig)
    );
    assert_eq!(
        AgentKind::Pi.run_program(&strings(&["pi"])),
        Program::Pi(PiProgram::Pi)
    );
    assert_eq!(
        AgentKind::Claude.run_program(&strings(&["claude"])),
        Program::Other("claude")
    );
}

#[test]
fn start_argv_runs_a_chosen_build() {
    assert_eq!(
        AgentKind::Pi.start_argv_with("pi-bolt", Some("go")),
        strings(&["pi-bolt", "go"])
    );
    assert_eq!(
        AgentKind::Pi.start_argv_with("pi-bolt", None),
        strings(&["pi-bolt"])
    );
    // The stock program stays the default.
    assert_eq!(AgentKind::Pi.start_argv(None), strings(&["pi"]));
}

#[test]
fn a_selection_picks_the_pi_build_and_no_other_agent() {
    // Only the pi agent's launch carries the choice.
    assert_eq!(
        AgentKind::Pi.selected_pi_program(Some(PiProgram::PiBolt)),
        Some(PiProgram::PiBolt)
    );
    assert_eq!(
        AgentKind::Claude.selected_pi_program(Some(PiProgram::PiBolt)),
        None
    );
    // The pi agent runs the selected build.
    assert_eq!(
        AgentKind::Pi.start_program(Some(PiProgram::PiBolt)),
        "pi-bolt"
    );
    assert_eq!(AgentKind::Pi.start_program(Some(PiProgram::Pig)), "pig");
    // Unset or stock: the stock program, as before.
    assert_eq!(AgentKind::Pi.start_program(None), "pi");
    assert_eq!(AgentKind::Pi.start_program(Some(PiProgram::Pi)), "pi");
    // Every other agent keeps its stock program whatever the choice.
    for kind in AgentKind::ALL {
        if kind == AgentKind::Pi {
            continue;
        }
        assert_eq!(kind.start_program(Some(PiProgram::PiBolt)), kind.binary());
        assert_eq!(kind.start_program(None), kind.binary());
    }
}

#[test]
fn start_argv_for_carries_the_selection_into_the_command() {
    assert_eq!(
        AgentKind::Pi.start_argv_for(Some(PiProgram::PiBolt), None),
        strings(&["pi-bolt"])
    );
    assert_eq!(
        AgentKind::Pi.start_argv_for(Some(PiProgram::PiBolt), Some("go")),
        strings(&["pi-bolt", "go"])
    );
    assert_eq!(
        AgentKind::Claude.start_argv_for(Some(PiProgram::PiBolt), Some("go")),
        strings(&["claude", "go"])
    );
    assert_eq!(AgentKind::Pi.start_argv_for(None, None), strings(&["pi"]));
}

#[test]
fn an_agent_is_startable_where_the_program_it_runs_is_installed() {
    let found = strings(&["claude", "pi-bolt"]);
    assert_eq!(
        AgentKind::startable(&found, Some(PiProgram::PiBolt)),
        [AgentKind::Claude, AgentKind::Pi]
    );
    // Neither the stock program nor another build is there.
    for choice in [None, Some(PiProgram::Pi), Some(PiProgram::Pig)] {
        assert_eq!(AgentKind::startable(&found, choice), [AgentKind::Claude]);
    }
}
