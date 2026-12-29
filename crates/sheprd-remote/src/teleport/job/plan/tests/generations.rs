use super::*;
use TerminalBackend::{Core, Herdr, Tmux};
use sheprd_client::herdr::PiProgram;

/// Where a tab goes when the destination runs `there`.
fn into(
    backend: TerminalBackend,
    preferred: TerminalBackend,
    kept: bool,
    there: &[TerminalBackend],
) -> Option<TerminalBackend> {
    destination_backend(backend, preferred, kept, |b| {
        b == Herdr || there.contains(&b)
    })
}

#[test]
fn tabs_keep_their_backend_unless_another_is_chosen_and_there() {
    // Herdr 1 → Herdr 1, unchanged; Herdr 2 → Herdr 2; tmux → tmux.
    assert_eq!(into(Herdr, Herdr, false, &[Core, Tmux]), Some(Herdr));
    assert_eq!(into(Core, Herdr, false, &[Core, Tmux]), Some(Core));
    assert_eq!(into(Tmux, Herdr, false, &[Core, Tmux]), Some(Tmux));
    // Herdr 1 → the backend chosen for new terminals.
    assert_eq!(into(Herdr, Core, false, &[Core]), Some(Core));
    assert_eq!(into(Herdr, Tmux, false, &[Core, Tmux]), Some(Tmux));
    // An app tab keeps its own backend over the chosen one.
    assert_eq!(into(Core, Tmux, false, &[Core, Tmux]), Some(Core));
    assert_eq!(into(Tmux, Core, false, &[Core, Tmux]), Some(Tmux));
}

#[test]
fn a_missing_backend_falls_back_to_the_chosen_one_then_herdr_1() {
    // Herdr 2 → Herdr 1, where the destination has no herdr-core.
    assert_eq!(into(Core, Herdr, false, &[]), Some(Herdr));
    assert_eq!(into(Herdr, Core, false, &[]), Some(Herdr));
    // tmux → Herdr 2 when tmux is missing but Herdr 2 is chosen.
    assert_eq!(into(Tmux, Core, false, &[Core]), Some(Core));
    assert_eq!(into(Tmux, Herdr, false, &[Core]), Some(Herdr));
}

#[test]
fn a_kept_destination_takes_any_backend_the_app_runs_but_never_herdr_1() {
    assert_eq!(into(Herdr, Herdr, true, &[Core]), Some(Core));
    assert_eq!(into(Herdr, Tmux, true, &[Core, Tmux]), Some(Tmux));
    assert_eq!(into(Herdr, Tmux, true, &[Core]), Some(Core));
    assert_eq!(into(Core, Tmux, true, &[Tmux]), Some(Tmux));
    assert_eq!(into(Tmux, Herdr, true, &[Core]), Some(Core));
    assert_eq!(into(Herdr, Tmux, true, &[]), None);
}

#[test]
fn only_backends_a_tab_may_land_in_are_probed() {
    assert_eq!(wanted(&[Herdr, Herdr], Herdr, false), [Herdr]);
    assert_eq!(wanted(&[Herdr, Tmux], Herdr, false), [Herdr, Tmux]);
    assert_eq!(wanted(&[Herdr], Core, false), [Core, Herdr]);
    assert_eq!(wanted(&[Herdr], Tmux, true), [Tmux, Core]);
}

fn target(from: TerminalBackend, into: TerminalBackend, kept: bool) -> TabTarget<'static> {
    TabTarget {
        from,
        into,
        kept,
        host: "Box",
    }
}

#[test]
fn a_tab_too_big_for_the_app_stays_in_herdr_1() {
    let ids: Vec<String> = (0..=MAX_PANES).map(|n| format!("p{n}")).collect();
    for app in [Core, Tmux] {
        let plan = |ids: &[String]| {
            plan_tree(
                target(Herdr, app, false),
                None,
                Node::row(ids).unwrap(),
                &[],
                &[],
                &mut 0,
            )
        };
        assert_eq!(plan(&ids).unwrap().into, Herdr);
        let small = plan(&ids[..2]).unwrap();
        assert_eq!(small.into, app);
        assert_eq!(small.generation, Herdr);
    }
}

#[test]
fn a_tab_too_big_for_herdr_2_is_refused_where_the_app_keeps_the_workspace() {
    let ids: Vec<String> = (0..=MAX_PANES).map(|n| format!("p{n}")).collect();
    let plan = |ids: &[String]| {
        plan_tree(
            target(Herdr, Core, true),
            None,
            Node::row(ids).unwrap(),
            &[],
            &[],
            &mut 0,
        )
    };
    assert!(matches!(
        plan(&ids),
        Err(Error::TabTooLarge { panes, most: MAX_PANES }) if panes == MAX_PANES + 1
    ));
    assert_eq!(plan(&ids[..MAX_PANES]).unwrap().into, Core);
}

#[test]
fn only_claude_resumes_into_tmux_where_others_hand_off() {
    let works: Vec<(String, Work, Option<String>)> = [
        ("a", AgentKind::Claude),
        ("b", AgentKind::Codex),
        ("c", AgentKind::Copilot),
    ]
    .into_iter()
    .map(|(id, agent)| (id.to_owned(), session(agent), None))
    .collect();
    let ids: Vec<String> = works.iter().map(|(id, ..)| id.clone()).collect();
    let all = installed(&["claude", "codex", "copilot"]);
    let actions = |into| {
        plan_tree(
            target(Herdr, into, false),
            None,
            Node::row(&ids).unwrap(),
            &works,
            &all,
            &mut 0,
        )
        .unwrap()
        .panes
        .into_iter()
        .map(|pane| pane.action)
        .collect::<Vec<_>>()
    };
    // tmux cannot show Codex or Copilot resuming, so they hand off; Claude
    // Code's own record confirms its resume.
    assert_eq!(
        actions(Tmux),
        [
            Action::Resume(AgentRun {
                agent: AgentKind::Claude,
                program: Program::Other("claude"),
            }),
            Action::Handoff {
                note: handoff_path(0),
                to: AgentKind::Codex,
                program: Program::Other("codex"),
            },
            Action::Handoff {
                note: handoff_path(1),
                to: AgentKind::Copilot,
                program: Program::Other("copilot"),
            },
        ]
    );
    // Herdr 1 and Herdr 2 report every agent's session.
    for into in [Herdr, Core] {
        assert!(
            actions(into)
                .iter()
                .all(|action| matches!(action, Action::Resume(_)))
        );
    }
}

#[test]
fn letta_into_tmux_hands_off_to_a_prompt_agent_or_is_refused() {
    let works = vec![("l".to_owned(), session(AgentKind::Letta), None)];
    let node = Node::Pane("l".into());
    // Letta cannot take a handoff prompt: with a fallback installed it hands
    // off to that fallback instead of running bare `letta`.
    let with_fallback = plan_tree(
        target(Herdr, Tmux, false),
        None,
        node.clone(),
        &works,
        &installed(&["letta", "claude"]),
        &mut 0,
    )
    .unwrap();
    assert_eq!(
        with_fallback.panes[0].action,
        Action::Handoff {
            note: handoff_path(0),
            to: AgentKind::Claude,
            program: Program::Other("claude"),
        }
    );
    // Without any prompt-taking fallback installed, the move is refused.
    let refused = plan_tree(
        target(Herdr, Tmux, false),
        None,
        node.clone(),
        &works,
        &installed(&["letta"]),
        &mut 0,
    );
    assert!(matches!(
        refused,
        Err(Error::TmuxHandoffUnavailable { agent: "letta", host }) if host == "Box"
    ));
    // Herdr 1 and Herdr 2 confirm Letta resumes directly.
    for into in [Herdr, Core] {
        let resumed = plan_tree(
            target(Herdr, into, false),
            None,
            node.clone(),
            &works,
            &installed(&["letta"]),
            &mut 0,
        )
        .unwrap();
        assert_eq!(
            resumed.panes[0].action,
            Action::Resume(AgentRun {
                agent: AgentKind::Letta,
                program: Program::Other("letta"),
            })
        );
    }
}

#[test]
fn a_pi_build_hands_off_into_tmux_as_itself() {
    let works = vec![(
        "p".to_owned(),
        Work::Session {
            agent: AgentKind::Pi,
            session: AgentSession {
                agent: "pi".into(),
                kind: SessionKind::Path,
                source: "herdr:pi".into(),
                value: "/h/s.jsonl".into(),
            },
            flags: vec![],
            program: Program::Pi(PiProgram::PiBolt),
        },
        None,
    )];
    // tmux cannot show pi resuming, so the move hands off — but it still
    // runs the chosen build, which the resume gate confirmed is installed.
    let plan = plan_tree(
        target(Herdr, Tmux, false),
        None,
        Node::Pane("p".into()),
        &works,
        &installed(&["pi-bolt"]),
        &mut 0,
    )
    .unwrap();
    assert_eq!(
        plan.panes[0].action,
        Action::Handoff {
            note: handoff_path(0),
            to: AgentKind::Pi,
            program: Program::Pi(PiProgram::PiBolt),
        }
    );
}

#[test]
fn a_program_with_joined_arguments_is_never_run_again() {
    let joined = |argv: &[&str], app: Option<&str>| core::Terminal {
        foreground: Some(core::Foreground {
            argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
            pid: Some(2),
            joined: true,
            ..Default::default()
        }),
        pid: Some(1),
        status: app.map(|app| core::Status {
            app: Some(app.into()),
            state: None,
        }),
        ..Default::default()
    };
    let check = |terminal: &core::Terminal, installed: &[&str]| {
        let installed: Vec<String> = installed.iter().map(|p| (*p).to_owned()).collect();
        let action = plan_action(&core::work(terminal, None), &installed, || handoff_path(0));
        refuse_joined(&action, "Mac")
    };
    assert!(matches!(
        check(&joined(&["python", "worker.py", "--name", "hello", "world"], None), &["python"]),
        Err(Error::ArgumentsJoined { program, host }) if program == "python" && host == "Mac"
    ));
    // A prompt-taking agent wrapped in Node becomes Action::Start when the
    // destination has Node but not the agent binary: joined argv must still
    // be refused rather than re-run.
    let wrapped_claude = joined(
        &["node", "/opt/cli.js", "--model", "opus", "4.5"],
        Some("claude"),
    );
    assert!(matches!(
        check(&wrapped_claude, &["node"]),
        Err(Error::ArgumentsJoined { program, host }) if program == "node" && host == "Mac"
    ));
    // When the destination has the agent binary, it hands off cleanly without
    // reusing the joined arguments.
    assert!(check(&wrapped_claude, &["claude", "node"]).is_ok());
    // A shell at its prompt needs no arguments.
    let mut shell = joined(&["-zsh"], None);
    shell.pid = Some(2);
    assert!(check(&shell, &[]).is_ok());
    // A resumed agent drops flags it cannot trust.
    let session = session(AgentKind::Claude);
    let Work::Session { session, .. } = session else {
        unreachable!()
    };
    let claude = joined(&["claude", "--model", "opus"], Some("claude"));
    let work = core::work(&claude, Some(&session));
    let Work::Session { flags, .. } = &work else {
        panic!("Claude resumes");
    };
    assert!(flags.is_empty());
    let resume = plan_action(&work, &["claude".into()], || handoff_path(0));
    assert!(refuse_joined(&resume, "Mac").is_ok());
}
