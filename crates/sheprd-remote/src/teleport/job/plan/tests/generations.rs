use super::*;
use TerminalBackend::{Core, Herdr, Tmux};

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

#[test]
fn a_tab_too_big_for_the_app_stays_in_herdr_1() {
    let ids: Vec<String> = (0..=MAX_PANES).map(|n| format!("p{n}")).collect();
    for app in [Core, Tmux] {
        let plan = |ids: &[String]| {
            plan_tree(
                (Herdr, app),
                false,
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
            (Herdr, Core),
            true,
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
            (Herdr, into),
            false,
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
            Action::Resume(AgentKind::Claude),
            Action::Handoff {
                note: handoff_path(0),
                to: AgentKind::Codex
            },
            Action::Handoff {
                note: handoff_path(1),
                to: AgentKind::Copilot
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
    let refused =
        |terminal: &core::Terminal| refuse_joined(terminal, &core::work(terminal, None), "Mac");
    assert!(matches!(
        refused(&joined(&["python", "worker.py", "--name", "hello", "world"], None)),
        Err(Error::ArgumentsJoined { program, host }) if program == "python" && host == "Mac"
    ));
    // A shell at its prompt, and an agent that starts afresh with a note,
    // need none.
    let mut shell = joined(&["-zsh"], None);
    shell.pid = Some(2);
    assert!(refused(&shell).is_ok());
    assert!(refused(&joined(&["claude", "--model", "opus"], Some("claude"))).is_ok());
    // A resumed agent drops flags it cannot trust.
    let session = session(AgentKind::Claude);
    let Work::Session { session, .. } = session else {
        unreachable!()
    };
    let claude = joined(&["claude", "--model", "opus"], Some("claude"));
    let Work::Session { flags, .. } = core::work(&claude, Some(&session)) else {
        panic!("Claude resumes");
    };
    assert!(flags.is_empty());
}
