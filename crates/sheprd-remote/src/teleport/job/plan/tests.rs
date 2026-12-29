#![allow(clippy::unwrap_used)]
use super::*;
use crate::teleport::launch::{AgentKind, AgentRun, handoff_path};
use crate::teleport::snapshot::{AgentSession, SessionKind};
use sheprd_client::herdr::PiProgram;

mod generations;

fn installed(programs: &[&str]) -> Vec<String> {
    programs.iter().map(|p| (*p).to_owned()).collect()
}

fn session(agent: AgentKind) -> Work {
    Work::Session {
        agent,
        session: AgentSession {
            agent: agent.name().into(),
            kind: SessionKind::Id,
            source: format!("herdr:{}", agent.name()),
            value: "id".into(),
        },
        flags: vec![],
        program: Program::Other(agent.binary()),
    }
}

#[test]
fn actions_resume_when_possible_and_hand_off_otherwise() {
    let note = || "note".to_owned();
    assert_eq!(
        plan_action(
            &session(AgentKind::Opencode),
            &installed(&["opencode"]),
            note
        ),
        Action::Resume(AgentRun {
            agent: AgentKind::Opencode,
            program: Program::Other("opencode"),
        })
    );
    // The destination lacks opencode, so the first available agent takes over.
    assert_eq!(
        plan_action(
            &session(AgentKind::Opencode),
            &installed(&["codex", "pi"]),
            note
        ),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Codex,
            program: Program::Other("codex"),
        }
    );
    assert_eq!(
        plan_action(&session(AgentKind::Claude), &installed(&[]), note),
        Action::Missing("claude".into())
    );
    let sessionless = Work::Agent {
        name: "claude".into(),
        argv: vec!["claude".into()],
    };
    assert_eq!(
        plan_action(&sessionless, &installed(&["claude"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Claude,
            program: Program::Other("claude"),
        }
    );
    // A known agent that cannot take a first prompt starts afresh.
    let droid = Work::Agent {
        name: "droid".into(),
        argv: vec!["droid".into(), "--auto".into(), "high".into()],
    };
    assert_eq!(
        plan_action(&droid, &installed(&["droid", "claude"]), note),
        Action::Start(vec!["droid".into(), "--auto".into(), "high".into()])
    );
    let copilot = Work::Agent {
        name: "copilot".into(),
        argv: vec!["copilot".into()],
    };
    assert_eq!(
        plan_action(&copilot, &installed(&["copilot"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Copilot,
            program: Program::Other("copilot"),
        }
    );
    assert_eq!(
        plan_action(&session(AgentKind::Copilot), &installed(&["copilot"]), note),
        Action::Resume(AgentRun {
            agent: AgentKind::Copilot,
            program: Program::Other("copilot"),
        })
    );
    let unknown = Work::Agent {
        name: "gemini".into(),
        argv: vec!["gemini".into(), "-y".into()],
    };
    assert_eq!(
        plan_action(&unknown, &installed(&["gemini"]), note),
        Action::Start(vec!["gemini".into(), "-y".into()])
    );
    assert_eq!(
        plan_action(&Work::Command(vec!["make".into()]), &installed(&[]), note),
        Action::Run(vec!["make".into()])
    );
    assert_eq!(
        plan_action(&Work::Shell, &installed(&[]), note),
        Action::Shell
    );
}

#[test]
fn a_pi_family_build_resumes_or_hands_off_as_itself() {
    let note = || "note".to_owned();
    let pi_bolt = Work::Session {
        agent: AgentKind::Pi,
        session: AgentSession {
            agent: "pi".into(),
            kind: SessionKind::Path,
            source: "herdr:pi".into(),
            value: "/h/s.jsonl".into(),
        },
        flags: vec![],
        program: Program::Pi(PiProgram::PiBolt),
    };
    // The destination has the build: the session resumes as itself.
    assert_eq!(
        plan_action(&pi_bolt, &installed(&["pi-bolt"]), note),
        Action::Resume(AgentRun {
            agent: AgentKind::Pi,
            program: Program::Pi(PiProgram::PiBolt),
        })
    );
    // Without the build, a fallback takes over with its own program.
    assert_eq!(
        plan_action(&pi_bolt, &installed(&["pi"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Pi,
            program: Program::Other("pi"),
        }
    );
    // Without any agent, the missing program is named.
    assert_eq!(
        plan_action(&pi_bolt, &installed(&[]), note),
        Action::Missing("pi-bolt".into())
    );
    // A sessionless pi-bolt pane hands off to the build when installed,
    // and to the stock program when it is not.
    let sessionless = Work::Agent {
        name: "pi".into(),
        argv: vec!["pi-bolt".into()],
    };
    assert_eq!(
        plan_action(&sessionless, &installed(&["pi", "pi-bolt"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Pi,
            program: Program::Pi(PiProgram::PiBolt),
        }
    );
    assert_eq!(
        plan_action(&sessionless, &installed(&["pi"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Pi,
            program: Program::Other("pi"),
        }
    );
    // A pi-bolt-only destination hands off as pi-bolt and keeps the note:
    // the gate tests the build the handoff would run, not the stock `pi`,
    // which would start the build afresh without the note.
    assert_eq!(
        plan_action(&sessionless, &installed(&["pi-bolt"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Pi,
            program: Program::Pi(PiProgram::PiBolt),
        }
    );
    // The same holds behind a wrapper: `npx pi-bolt` on a pi-bolt-only
    // destination hands off as pi-bolt.
    let wrapped = Work::Agent {
        name: "pi".into(),
        argv: vec!["npx".into(), "pi-bolt".into()],
    };
    assert_eq!(
        plan_action(&wrapped, &installed(&["pi-bolt"]), note),
        Action::Handoff {
            note: "note".into(),
            to: AgentKind::Pi,
            program: Program::Pi(PiProgram::PiBolt),
        }
    );
}

#[test]
fn notes_are_numbered_only_when_handed_off() {
    let notes = std::cell::Cell::new(0);
    let next = || {
        let path = handoff_path(notes.get());
        notes.set(notes.get() + 1);
        path
    };
    assert_eq!(
        plan_action(&session(AgentKind::Claude), &installed(&["claude"]), next),
        Action::Resume(AgentRun {
            agent: AgentKind::Claude,
            program: Program::Other("claude"),
        })
    );
    assert_eq!(notes.get(), 0);
    assert!(matches!(
        plan_action(&session(AgentKind::Pi), &installed(&["claude"]), next),
        Action::Handoff { note, .. } if note == ".herdr/teleport/handoff-1.md"
    ));
    assert_eq!(notes.get(), 1);
}

/// A sessionless pane behind a wrapper hides the build in its arguments.
/// The destination is asked for it too, so the handoff keeps that build
/// rather than falling back to the stock program or the bare wrapper.
#[test]
fn a_wrapped_pi_family_build_is_probed_and_keeps_its_handoff() {
    for argv in [["npx", "pi-bolt"], ["node", "/x/pi-bolt.js"]] {
        let work = Work::Agent {
            name: "pi".into(),
            argv: argv.map(str::to_owned).to_vec(),
        };
        let programs = probe_programs([&work]);
        assert!(programs.contains(&argv[0]));
        // What a destination with both the wrapper and the build answers.
        let found: Vec<String> = programs
            .into_iter()
            .filter(|program| [argv[0], "pi", "pi-bolt"].contains(program))
            .map(str::to_owned)
            .collect();
        assert!(
            matches!(
                plan_action(&work, &found, String::new),
                Action::Handoff {
                    to: AgentKind::Pi,
                    program: Program::Pi(PiProgram::PiBolt),
                    ..
                }
            ),
            "{argv:?}"
        );
    }

    // A non-pi agent adds no variant beyond its own program.
    let claude = Work::Agent {
        name: "claude".into(),
        argv: vec!["claude".into()],
    };
    let programs = probe_programs([&claude]);
    assert!(programs.contains(&"claude"));
    assert!(!programs.iter().any(|p| matches!(*p, "pi-bolt" | "pig")));
}
