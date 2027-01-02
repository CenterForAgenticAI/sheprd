//! A sleeping chat goes on in an updated program with all it showed.

use std::time::{Duration, Instant};

use sheprd_chat_protocol::{
    Attachment, Author, Device, EndpointId, EntryId, Image, PullRequest, PullRequestAction, Via,
    load_watch::Metric, thread::ThreadId,
};

use super::super::briefs::HeldCreator;
use super::harnesses::requests;
use super::kept::{reopen, work};
use super::threads::{respond_as, start};
use super::*;

fn later(minutes: u64) -> Instant {
    Instant::now() + Duration::from_secs(minutes * 60)
}

fn config_in(dir: &std::path::Path, id: ThreadId) -> Config {
    Config {
        choices: Some(vec![Agent::Claude, Agent::Codex]),
        cwd: work(),
        given: crate::mcp::Given::Launched { reads: true },
        thread: Some(reopen(dir, id)),
        ..config()
    }
}

/// A kept chat that finished a turn, with a picture after its reply.
fn finished(dir: &std::path::Path, id: ThreadId) -> Harness {
    let mut chat = harness_with(config_in(dir, id));
    chat.session.start();
    let initialize = chat.last_request("initialize")["id"].as_i64().unwrap();
    chat.respond(
        initialize,
        json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}),
    );
    let new = chat.last_request("session/new")["id"].as_i64().unwrap();
    chat.respond(
        new,
        json!({"sessionId": "s1", "modes": {"currentModeId": "plan", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]}}),
    );
    chat.session.configure_idle(30);
    let turn = prompt(&mut chat, 1, "first");
    chat.agent_says("answer");
    let image = Image::new("image/png", "aGVsbG8=".to_owned());
    let picture = chat
        .session
        .projector
        .image(Author::Agent, image.unwrap(), Some("shown".into()));
    chat.session.emit(picture);
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    chat
}

fn sleep(chat: &mut Harness) {
    assert!(chat.session.idle_at(later(31), |_, _| true));
    chat.input(Input::AgentExited {
        harness: HarnessId(0),
        code: None,
        stderr: vec![],
    });
}

/// The chat in a new program, through the file's format.
fn moved(chat: Harness, handover: Handover, dir: &std::path::Path, id: ThreadId) -> Harness {
    let bytes = serde_json::to_vec(&handover).unwrap();
    drop(chat);
    let mut handover: Handover = serde_json::from_slice(&bytes).unwrap();
    handover.check().unwrap();
    let history = handover.history();
    let ids: Vec<EntryId> = history.entries.iter().map(|entry| entry.id).collect();
    let mut next = harness_with(Config {
        history: Some(history),
        load: Some(handover.session().to_owned()),
        require_load: true,
        ..config_in(dir, id)
    });
    next.session.configure_idle(30);
    next.session.take_over(handover, &ids);
    next
}

fn kinds(chat: &Harness) -> Vec<EntryKind> {
    let entries = &chat.transcript().entries;
    entries.iter().map(|entry| entry.kind.clone()).collect()
}

#[test]
fn an_updated_program_shows_the_same_chat_and_wakes_its_agent_with_the_next_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    chat.session.emit(Change::PullRequest {
        pull_request: PullRequest {
            actions: vec![PullRequestAction::Created],
            ..PullRequest::parse("https://github.com/o/r/pull/7").unwrap()
        },
    });
    chat.session.watches.clear();
    chat.session.emit(Change::AutoAccept { on: true });
    chat.session.transcript.named_model = Some("sonnet".into());
    chat.session.transcript.checks_stale_through = Some(chat.transcript().entries[1].id);
    let temporary = sheprd_chat_protocol::Setting {
        id: "model".into(),
        value: sheprd_chat_protocol::OptionValue::Choice { id: "opus".into() },
    };
    chat.session.picks.role_model = Some(temporary.clone());
    sleep(&mut chat);
    let before = chat.transcript().clone();
    let shown = kinds(&chat);
    let handover = chat.session.hand_off().unwrap();

    let mut chat = moved(chat, handover, dir.path(), id);
    assert_eq!(kinds(&chat), shown);
    let now = chat.transcript();
    assert_eq!(now.named_model, before.named_model);
    assert_eq!(now.checks_stale_through, Some(now.entries[1].id));
    assert_eq!(chat.session.picks.role_model, Some(temporary));
    assert_eq!(now.status, Status::Idle);
    assert_eq!(now.modes, before.modes);
    assert_eq!(now.pull_requests, before.pull_requests);
    assert_eq!(now.inbox, before.inbox);
    assert_eq!(now.usage, before.usage);
    assert!(now.auto_accept);
    assert_eq!(now.thread.as_ref().map(|t| t.id), Some(id));
    // Nothing started: the agent still sleeps.
    assert!(chat.agent.try_iter().next().is_none());

    let flow = chat.input(Input::Command {
        conn: ConnId(1),
        id: CommandId::random(),
        command: Command::Prompt {
            text: "next".into(),
            attachments: Vec::<Attachment>::new(),
            origin: None,
        },
    });
    assert_eq!(
        flow,
        Flow::Launch {
            agent: Agent::Claude,
            harness: HarnessId(0),
            load: Some("s1".into()),
        }
    );
    let (agent, open) = start(&mut chat, 0, json!({"loadSession": true}));
    assert_eq!(open["method"], "session/load");
    respond_as(
        &mut chat,
        0,
        open["id"].as_i64().unwrap(),
        json!({"sessionId": "s1", "modes": {"currentModeId": "default", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]}}),
    );
    // The mode it was left in comes back before the prompt goes.
    let settings = requests(&agent);
    assert_eq!(settings[0]["params"]["modeId"], "plan");
    respond_as(&mut chat, 0, settings[0]["id"].as_i64().unwrap(), json!({}));
    let sent = requests(&agent);
    assert_eq!(sent[0]["method"], "session/prompt");
    assert_eq!(sent[0]["params"]["prompt"][0]["text"], "next");
    // No notice says the conversation was continued or handed over.
    let mut expected = shown;
    expected.push(kinds(&chat).last().unwrap().clone());
    assert_eq!(kinds(&chat), expected);
}

#[test]
fn an_updated_program_does_not_tell_the_agent_again_what_it_heard() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    // What a chat with a `sheprd` command is told with its first prompt.
    let here = || Some(Origin::new(Device::Desktop, Via::Local));
    let note = chat.session.context.before(here()).unwrap();
    // The next one leaves out what the first said.
    let next = chat.session.context.before(here());
    assert_ne!(next.as_ref(), Some(&note));
    let EntryKind::User { note: told, .. } = &mut chat.session.transcript.entries[0].kind else {
        panic!("the prompt comes first");
    };
    *told = Some(note);
    sleep(&mut chat);
    let handover = chat.session.hand_off().unwrap();
    let mut chat = moved(chat, handover, dir.path(), id);
    assert_eq!(chat.session.context.before(here()), next);
}

#[test]
fn a_second_update_loses_nothing_and_writes_nothing_twice() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    sleep(&mut chat);
    let shown = kinds(&chat);
    let file = |dir: &std::path::Path| {
        sheprd_chat_protocol::thread::file::Contents::read(&dir.join(format!("{id}.jsonl")))
            .unwrap()
            .entries
    };
    let handover = chat.session.hand_off().unwrap();
    let kept = file(dir.path());
    let mut chat = moved(chat, handover, dir.path(), id);
    let handover = chat.session.hand_off().unwrap();
    assert_eq!(file(dir.path()), kept);
    let chat = moved(chat, handover, dir.path(), id);
    assert_eq!(kinds(&chat), shown);
    assert_eq!(file(dir.path()), kept);
}

#[test]
fn an_update_waits_for_a_sleeping_chats_new_role() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = finished(dir.path(), ThreadId::random());
    sleep(&mut chat);
    chat.command(
        1,
        Command::SetRole {
            role: Some(Box::new(roles::auditor())),
        },
    );
    assert!(chat.transcript().asleep);
    assert!(chat.session.hand_off().is_none());

    // Undoing the pick before a prompt leaves nothing for the agent to hear.
    chat.command(1, Command::SetRole { role: None });
    assert!(chat.session.hand_off().is_some());
}

#[test]
fn an_update_waits_for_edits_and_clears_of_a_delivered_role() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = finished(dir.path(), ThreadId::random());
    let mut role = roles::auditor();
    chat.command(
        1,
        Command::SetRole {
            role: Some(Box::new(role.clone())),
        },
    );
    let turn = prompt(&mut chat, 1, "review this");
    chat.respond(turn, json!({"stopReason": "end_turn"}));
    sleep(&mut chat);
    assert!(chat.session.hand_off().is_some());

    // Editing instructions alone does not add a visible role boundary.
    role.instructions = "Review the documentation.".into();
    chat.command(
        1,
        Command::UpdateRole {
            role: Box::new(role),
        },
    );
    assert!(!chat.session.picks.role_pending);
    assert!(chat.session.hand_off().is_none(), "edited instructions");
    chat.command(1, Command::SetRole { role: None });
    assert!(chat.session.hand_off().is_none(), "pending clear");
}

#[test]
fn a_chat_that_holds_more_stays_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    assert!(chat.session.hand_off().is_none(), "its agent runs");
    assert!(chat.session.idle_at(later(31), |_, _| true));
    assert!(chat.session.hand_off().is_none(), "its agent is stopping");
    chat.input(Input::AgentExited {
        harness: HarnessId(0),
        code: None,
        stderr: vec![],
    });
    let pull = PullRequest::parse("https://github.com/o/r/pull/7").unwrap();
    chat.session
        .watches
        .watch(&pull, false, Instant::now())
        .unwrap();
    assert!(chat.session.hand_off().is_none(), "it watches");
    chat.session.watches.clear();
    let now = Instant::now();
    for metric in Metric::ALL {
        chat.session.watches.load(metric).watch(40, 30, now);
        assert!(chat.session.hand_off().is_none(), "it waits for {metric:?}");
        chat.session.watches.clear();
    }
    chat.session.watches.disk.watch(50, now);
    assert!(chat.session.hand_off().is_none(), "it waits for disk space");
    chat.session.watches.clear();
    let draft = |text: &str| Draft {
        text: text.into(),
        ..Draft::default()
    };
    chat.session.transcript.draft = Some(draft("unsent"));
    assert!(chat.session.hand_off().is_none(), "the person types");
    chat.session.transcript.draft = Some(draft(""));
    assert!(chat.session.hand_off().is_some());
}

#[test]
fn the_creator_goes_along_and_news_for_the_agent_is_told_first() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    let held = HeldCreator {
        endpoint: EndpointId::random(),
        finished: true,
        task: Some("Fix the relay".to_owned()),
    };
    chat.session.briefs.own = Some(EndpointId::random());
    chat.session.hold_again(held.clone());
    sleep(&mut chat);
    let tree = dir.path().join("fix-relay");
    std::fs::create_dir(&tree).unwrap();
    std::fs::write(tree.join(".git"), "gitdir: elsewhere").unwrap();
    let worktree = sheprd_chat_protocol::StartedWorktree {
        branch: None,
        path: tree.clone(),
        space: None,
    };
    chat.session.watch_worktree(worktree).unwrap();
    let handover = chat.session.hand_off().expect("a worktree alone may wait");
    assert_eq!(handover.held_creator(), Some(&held));
    chat.session.briefs.children.space_left(&tree, None, &[]);
    assert!(chat.session.hand_off().is_none(), "the agent is to hear");
}

#[test]
fn an_update_puts_a_resting_chat_to_sleep_sooner_unless_it_never_sleeps() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = finished(dir.path(), ThreadId::random());
    assert!(!chat.session.idle_at(later(5), |_, _| true));
    chat.session.update_waits(Instant::now());
    assert!(!chat.session.idle_at(later(1), |_, _| true));
    assert!(chat.session.idle_at(later(5), |_, _| true));

    let mut never = finished(dir.path(), ThreadId::random());
    never.session.configure_idle(0);
    never.session.update_waits(Instant::now());
    assert!(!never.session.idle_at(later(90), |_, _| true));
}

#[test]
fn leaving_closes_the_programs_own_view_and_only_drops_clients() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = finished(dir.path(), ThreadId::random());
    let own = chat.subscribe(1, true, None);
    let client = chat.subscribe(2, false, None);
    drain(&own);
    drain(&client);
    chat.session.leave();
    assert!(matches!(drain(&own)[..], [ServerMessage::Bye { .. }]));
    assert!(drain(&client).is_empty());
    assert!(client.recv().is_err());
}

/// A frozen chat's conversation waits on disk, which the handover needs.
#[test]
fn a_chat_whose_conversation_is_away_moves_with_all_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    sleep(&mut chat);
    let shown = kinds(&chat);
    chat.session.shelve_at(later(60));
    assert!(chat.session.shelf.holds());
    let handover = chat.session.hand_off().unwrap();
    let mut chat = moved(chat, handover, dir.path(), id);
    assert_eq!(kinds(&chat), shown);
    // It leaves the new program's memory as well, and moves on from there.
    chat.session.shelve_at(later(60));
    assert!(chat.session.shelf.holds());
    let handover = chat.session.hand_off().unwrap();
    let chat = moved(chat, handover, dir.path(), id);
    assert_eq!(kinds(&chat), shown);
}

#[test]
fn a_moved_chat_keeps_its_idle_time_wakes_on_return_and_may_sleep_again() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut chat = finished(dir.path(), id);
    chat.session.transcript.idle_sleep = Some(30);
    chat.session.set_idle_sleep(10);
    sleep(&mut chat);
    let mut handover = chat.session.hand_off().unwrap();
    let history = handover.history();
    let ids: Vec<EntryId> = history.entries.iter().map(|entry| entry.id).collect();
    drop(chat);
    let mut chat = harness_with(Config {
        history: Some(history),
        load: Some("s1".to_owned()),
        require_load: true,
        ..config_in(dir.path(), id)
    });
    chat.session.configure_idle(30);
    chat.session.transcript.idle_sleep = Some(30);
    chat.session.take_over(handover, &ids);
    assert!(chat.transcript().asleep);
    assert_eq!(chat.transcript().idle_sleep, Some(10));

    let flow = chat.input(Input::Command {
        conn: ConnId(1),
        id: CommandId::random(),
        command: Command::Wake,
    });
    assert!(matches!(flow, Flow::Launch { load: Some(session), .. } if session == "s1"));
    assert!(!chat.transcript().asleep);
    let (agent, open) = start(&mut chat, 0, json!({"loadSession": true}));
    respond_as(
        &mut chat,
        0,
        open["id"].as_i64().unwrap(),
        json!({"sessionId": "s1", "modes": {"currentModeId": "plan", "availableModes": [
            {"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]}}),
    );
    assert!(requests(&agent).is_empty(), "nothing was asked of it");
    chat.session.config.given = crate::mcp::Given::Launched { reads: true };
    assert!(!chat.session.idle_at(later(9), |_, _| true));
    assert!(chat.session.idle_at(later(11), |_, _| true));
}
