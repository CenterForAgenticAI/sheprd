use super::*;
use sheprd_client::herdr::PiProgram;

#[test]
fn resumed_flags_leave_paths_outside_the_checkout_alone() {
    let flags = strings(&[
        "--settings",
        "/backup/work/app/settings.json",
        "--settings=/backup/work/app/settings.json",
        "--add-dir=/work/application",
        "--settings=/work/app/settings.json",
    ]);
    assert_eq!(
        resume_command(
            AgentRun {
                agent: AgentKind::Claude,
                program: Program::Other("claude"),
            },
            "session-1",
            &flags,
            "/work/app",
            "/dest/app"
        ),
        strings(&[
            "claude",
            "--resume",
            "session-1",
            "--settings",
            "/backup/work/app/settings.json",
            "--settings=/backup/work/app/settings.json",
            "--add-dir=/work/application",
            "--settings=/dest/app/settings.json"
        ])
    );
}

#[test]
fn resumed_flags_move_but_destination_session_paths_do_not_move_twice() {
    assert_eq!(
        resume_command(
            AgentRun {
                agent: AgentKind::Pi,
                program: Program::Other("pi"),
            },
            "/work/moved/session.jsonl",
            &strings(&[
                "--settings=/work/config.json",
                "--add-dir",
                "/work/lib",
                "--model",
                "selected"
            ]),
            "/work",
            "/work/moved",
        ),
        strings(&[
            "pi",
            "--session",
            "/work/moved/session.jsonl",
            "--settings=/work/moved/config.json",
            "--add-dir",
            "/work/moved/lib",
            "--model",
            "selected"
        ])
    );
}

#[test]
fn a_session_must_belong_to_the_detected_agent() {
    for agent in AgentKind::ALL.into_iter().filter(|agent| agent.carries()) {
        let recorded = session(agent.name(), SessionKind::Id, "session-1");
        for detected in AgentKind::ALL.into_iter().filter(|other| *other != agent) {
            assert!(matches!(
                Work::classify(
                    &pane(Some(detected.name()), Some(recorded.clone())),
                    &running(&[detected.binary()]),
                ),
                Work::Agent { .. }
            ));
        }
        assert!(matches!(
            Work::classify(&pane(None, Some(recorded)), &ProcessInfo::default()),
            Work::Shell
        ));
    }
}

#[test]
fn a_pi_family_build_resumes_under_its_own_name() {
    assert_eq!(
        resume_command(
            AgentRun {
                agent: AgentKind::Pi,
                program: Program::Pi(PiProgram::PiBolt),
            },
            "/work/moved/session.jsonl",
            &[],
            "/work",
            "/work/moved",
        ),
        strings(&["pi-bolt", "--session", "/work/moved/session.jsonl"])
    );
}
