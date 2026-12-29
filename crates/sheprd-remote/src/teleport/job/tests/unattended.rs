//! What a move nobody reviews refuses, and what it tells the chat that asked.

use super::{
    chat::{ENDPOINT, chat as chat_with_arguments, start, state},
    *,
};
use crate::teleport::snapshot::AgentSession;
use crate::teleport::unattended::{Refusal, check, sole, standing, tell, tells};
use sheprd_chat_protocol::{CommandId, MoveNews};

fn asker() -> EndpointId {
    ENDPOINT.parse().unwrap()
}

/// The chat, started without arguments of its own as most are.
fn chat(source: &Path, destination: &Path) {
    chat_with_arguments(source, destination);
    for file in [source.join("get-t1"), destination.join("agent")] {
        let mut terminal: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        terminal["foreground"]["argv"] = serde_json::json!(["/apps/sheprd-acp", "codex"]);
        write(&file, terminal.to_string());
    }
}

fn running() -> AtomicBool {
    AtomicBool::new(false)
}

fn refused(fixture: &Fixture) -> Refusal {
    check(&fixture.destination, &fixture.review, &asker()).unwrap_err()
}

/// Every pane's action becomes `action`.
fn with(mut fixture: Fixture, action: Action) -> Fixture {
    for tab in &mut fixture.review.tabs {
        for pane in &mut tab.panes {
            pane.action = action.clone();
        }
    }
    fixture
}

#[test]
fn a_chat_that_goes_on_there_needs_no_person() {
    let fixture = Fixture::prepared(chat).unwrap();
    check(&fixture.destination, &fixture.review, &asker()).unwrap();
    // The one that asked must be among those that move.
    assert_eq!(
        check(&fixture.destination, &fixture.review, &EndpointId::random()),
        Err(Refusal::AskerStays)
    );
    let outcome = start(&fixture).unwrap();
    let [arrival] = &outcome.chats[..] else {
        panic!("one chat: {:?}", outcome.chats);
    };
    assert_eq!(arrival.from, asker());
    let Landed::New { checkout, .. } = &outcome.workspace else {
        panic!("expected a new worktree");
    };
    assert_eq!(arrival.cwd, *checkout);
}

#[test]
fn everything_a_person_should_decide_is_refused() {
    let host = || "Destination".to_owned();
    let fixture = || Fixture::prepared(chat).unwrap();
    let program = || "codex".to_owned();
    let lost = Refusal::HistoryLost {
        program: program(),
        host: host(),
    };
    let handoff = Action::Handoff {
        note: "note".into(),
        to: AgentKind::Codex,
        program: Program::Other("codex"),
    };
    assert_eq!(refused(&with(fixture(), handoff)), lost);
    let afresh = Action::NewChat(sheprd_chat_protocol::Agent::Codex);
    assert_eq!(refused(&with(fixture(), afresh)), lost);
    let argv = || vec!["make".to_owned()];
    let again = Refusal::CommandAgain {
        program: program(),
        host: host(),
    };
    assert_eq!(refused(&with(fixture(), Action::Run(argv()))), again);
    assert_eq!(refused(&with(fixture(), Action::Start(argv()))), again);
    assert_eq!(
        refused(&with(fixture(), Action::Missing(program()))),
        Refusal::ProgramMissing {
            program: program(),
            host: host(),
        }
    );
    let mut token = fixture();
    token.review.github = GitHubAccess::Token;
    assert_eq!(refused(&token), Refusal::GitHubToken { host: host() });
    token.review.github = GitHubAccess::Unavailable;
    assert_eq!(refused(&token), Refusal::GitHubUnavailable { host: host() });
}

#[test]
fn arguments_nobody_saw_start_nothing_on_another_host() {
    let refusal = Refusal::Arguments {
        program: "codex".into(),
        host: "Destination".into(),
    };
    let fixture = || Fixture::prepared(chat_with_arguments).unwrap();
    assert_eq!(refused(&fixture()), refusal);
    let afresh = Action::NewChat(sheprd_chat_protocol::Agent::Codex);
    assert_eq!(refused(&with(fixture(), afresh)), refusal);
}

#[test]
fn an_agent_in_a_terminal_never_starts_on_another_host_unasked() {
    // With options, and without any it shows.
    for flags in [vec!["--yolo".to_owned()], Vec::new()] {
        let mut fixture = Fixture::prepared(chat).unwrap();
        check(&fixture.destination, &fixture.review, &asker()).unwrap();
        let mut pane = fixture.review.tabs[0].panes[0].clone();
        pane.work = Work::Session {
            agent: AgentKind::Codex,
            program: Program::Other("codex"),
            session: AgentSession {
                source: "test".into(),
                agent: "codex".into(),
                kind: SessionKind::Id,
                value: "session-2".into(),
            },
            flags,
        };
        pane.action = Action::Resume(AgentRun {
            agent: AgentKind::Codex,
            program: Program::Other("codex"),
        });
        fixture.review.tabs[0].panes.push(pane);
        assert_eq!(
            refused(&fixture),
            Refusal::TerminalAgent {
                program: "codex".into(),
                host: "Destination".into(),
            }
        );
    }
}

#[test]
fn a_new_chat_for_one_without_history_loses_nothing_but_cannot_be_the_asker() {
    let fixture = Fixture::prepared(|source, destination| {
        chat(source, destination);
        write(&source.join("state"), r#"{"agent":null,"idle":true}"#);
    })
    .unwrap();
    assert_eq!(refused(&fixture), Refusal::AskerStays);
}

#[test]
fn a_repository_is_never_guessed() {
    let candidate = Fixture::prepared(chat).unwrap().destination;
    let refusal = |candidates| match sole(candidates) {
        Err(Error::Unattended(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    let host = || "Destination".to_owned();
    // The fixture's repositories share only their name.
    assert_eq!(
        refusal(vec![candidate.clone()]),
        Refusal::NameMatch { host: host() }
    );
    assert_eq!(
        refusal(vec![candidate.clone(), candidate.clone()]),
        Refusal::SeveralRepositories { host: host() }
    );
    let Destination::Open { repository, .. } = candidate.destination.clone() else {
        panic!("open");
    };
    let to = |destination| Candidate {
        destination,
        ..candidate.clone()
    };
    assert_eq!(
        refusal(vec![to(Destination::Reclaim {
            repository: repository.clone(),
            workspace_id: "w1".into(),
            keeping: Keeping::Herdr1,
        })]),
        Refusal::Reclaim { host: host() }
    );
    let sure = to(Destination::Open {
        repository,
        reason: MatchReason::Origin,
    });
    assert!(sole(vec![sure]).is_ok());
}

#[test]
fn a_worktree_is_idle_once_all_its_chats_are() {
    let fixture = Fixture::prepared(chat).unwrap();
    let source = &fixture.source;
    let stands = || {
        standing(
            &source.place,
            &source.repo_key,
            &source.repo_label,
            &asker(),
            &[asker(), EndpointId::random()],
            &running(),
        )
    };
    let standing = stands().unwrap();
    assert!(standing.idle);
    assert_eq!(standing.identity.name, "repo");
    // Idle to the daemon, while a command it started still runs.
    write(&fixture.source_home.join("state"), state(false, 7));
    assert!(!stands().unwrap().idle);
    // One that could not be told how the move ended never starts it.
    write(&fixture.source_home.join("older"), "");
    assert!(matches!(
        stands(),
        Err(Error::ChatProgramMissing { host }) if host == "Source"
    ));
}

#[test]
fn news_is_told_again_under_the_same_id_when_the_answer_is_lost() {
    let fixture = Fixture::prepared(chat).unwrap();
    let place = &fixture.destination.place;
    tells(place, &running()).unwrap();
    let id = CommandId::random();
    let news = MoveNews::Stayed {
        host: "Source".into(),
        reason: "It's not busy; $(touch /tmp/no)".into(),
    };
    tell(place, &asker(), id, &news, &running()).unwrap();
    let read = |name: &str| fs::read_to_string(fixture.destination_home.join(name)).unwrap();
    assert_eq!(
        read("told"),
        format!("{ENDPOINT} {0}\n{ENDPOINT} {0}\n", id.0)
    );
    assert_eq!(
        serde_json::from_str::<MoveNews>(&read("news")).unwrap(),
        news
    );
}
