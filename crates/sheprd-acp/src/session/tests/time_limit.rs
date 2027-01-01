use super::{harnesses::choosing, kept::kept, *};
use sheprd_chat_protocol::{Attachment, Device, Via, thread::ThreadId, time_limit};
use std::time::{Duration, Instant};

const HOUR: Duration = Duration::from_secs(3600);

fn limit(h: &mut Harness, seconds: Option<u32>, loosen: bool) -> Option<Rejection> {
    let id = h.command(1, Command::SetTimeLimit { seconds, loosen });
    answer(h, id)
}

fn answer(h: &Harness, id: CommandId) -> Option<Rejection> {
    let handled = h.session.handled.iter().find(|(known, _)| *known == id);
    handled.unwrap().1
}

fn send(h: &mut Harness, text: &str, origin: Option<Origin>) -> CommandId {
    h.command(
        1,
        Command::Prompt {
            text: text.into(),
            attachments: vec![],
            origin,
        },
    )
}

fn person() -> Option<Origin> {
    Some(Origin::new(Device::Desktop, Via::Local))
}

fn methods(h: &Harness) -> Vec<String> {
    let lines = h.agent.try_iter();
    lines
        .filter_map(|line| serde_json::from_slice::<Value>(&line).ok())
        .filter_map(|line| line["method"].as_str().map(str::to_owned))
        .collect()
}

fn killed(h: &mut Harness) {
    let harness = h.session.harness;
    h.input(Input::AgentExited {
        code: None,
        harness,
        stderr: vec!["Terminated".into()],
    });
}

/// Attaches `conn` as a tool of the chat's own agent.
fn agents_own(h: &mut Harness, conn: u64) {
    let caps = ClientCaps {
        speaker: Speaker::Agent,
        ..ClientCaps::default()
    };
    drop(h.subscribe_with(conn, false, None, caps));
}

/// A chat an hour into a turn, stopped with its agent gone.
fn stopped(dir: &std::path::Path) -> Harness {
    let mut h = kept(dir, ThreadId::random(), None);
    assert_eq!(limit(&mut h, Some(3600), true), None);
    let turn = prompt(&mut h, 1, "work");
    h.session.tick(Instant::now() + HOUR);
    h.respond(turn, json!({"stopReason": "cancelled"}));
    h.session.tick(Instant::now() + HOUR);
    assert!(h.session.take_kill());
    killed(&mut h);
    assert!(matches!(
        h.transcript().status,
        Status::Exited { restarts: true, .. }
    ));
    h
}

#[test]
fn the_turn_is_cancelled_on_time_and_the_queue_waits() {
    let mut h = ready();
    limit(&mut h, Some(3600), true);
    let turn = prompt(&mut h, 1, "work");
    send(&mut h, "then this", person());
    methods(&h);
    h.session.tick(Instant::now() + HOUR / 2);
    assert!(methods(&h).is_empty());
    assert!(!h.session.take_kill());
    h.session.tick(Instant::now() + HOUR);
    assert_eq!(methods(&h), ["session/cancel"]);
    assert!(h.transcript().time_limit.unwrap().reached);
    assert!(h.transcript().queued[0].held);
    assert!(
        h.notices()
            .iter()
            .any(|(_, text)| text.contains("Time is up"))
    );
    h.respond(turn, json!({"stopReason": "cancelled"}));
    assert_eq!(*h.prompts.borrow(), ["work"]);
    // The agent goes too: a background task of its could start it again.
    h.session.tick(Instant::now() + HOUR);
    assert!(h.session.take_kill());
    assert!(!h.session.take_kill());
}

#[test]
fn an_agent_that_ignores_the_cancel_is_ended_anyway() {
    let mut h = ready();
    limit(&mut h, Some(3600), true);
    prompt(&mut h, 1, "work");
    let end = Instant::now() + HOUR;
    h.session.tick(end);
    h.agent_says("still going");
    h.session.tick(end + Duration::from_secs(1));
    assert!(!h.session.take_kill());
    assert!(h.session.next_tick().unwrap() <= end + Duration::from_secs(5));
    h.session.tick(end + Duration::from_secs(5));
    assert!(h.session.take_kill());
}

#[test]
fn a_computer_that_slept_past_the_end_stops_on_waking() {
    let mut h = ready();
    limit(&mut h, Some(3600), true);
    prompt(&mut h, 1, "work");
    // The monotonic clock stood still; the wall clock did not.
    assert!(h.session.next_tick().unwrap() <= Instant::now() + Duration::from_secs(5));
    h.session
        .poll_time_limit_at(Instant::now(), now_ms() + 3_600_001);
    assert!(h.transcript().time_limit.unwrap().reached);
}

#[test]
fn only_the_person_starts_a_stopped_chat_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = stopped(dir.path());
    let auto = person().map(|origin| Origin {
        auto: true,
        ..origin
    });
    for origin in [None, Some(Origin::automation()), auto] {
        let id = send(&mut h, "carry on", origin);
        assert_eq!(answer(&h, id), Some(Rejection::TimeLimit));
        assert!(h.transcript().time_limit.unwrap().reached);
        assert!(matches!(h.transcript().status, Status::Exited { .. }));
    }
    // Asking how it stands is not writing to the agent.
    send(&mut h, "/timer", person());
    assert!(h.transcript().time_limit.unwrap().reached);
    let id = send(&mut h, "carry on", person());
    assert_eq!(answer(&h, id), None);
    assert_eq!(h.transcript().time_limit, None);
    // The agent starts again.
    assert_eq!(h.transcript().status, Status::Starting);
    assert_eq!(h.transcript().queued.last().unwrap().text, "carry on");
}

#[test]
fn a_prompt_sent_while_the_agent_is_ending_reaches_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = kept(dir.path(), ThreadId::random(), None);
    limit(&mut h, Some(3600), true);
    let turn = prompt(&mut h, 1, "work");
    h.session.tick(Instant::now() + HOUR);
    send(&mut h, "one more thing", person());
    assert_eq!(h.transcript().time_limit, None);
    h.respond(turn, json!({"stopReason": "cancelled"}));
    assert_eq!(
        *h.prompts.borrow(),
        ["work"],
        "not to the agent being ended"
    );
    h.session.tick(Instant::now());
    assert!(h.session.take_kill());
    killed(&mut h);
    // The agent starts again.
    assert_eq!(h.transcript().status, Status::Starting);
    let queued = &h.transcript().queued;
    assert_eq!(queued.len(), 1);
    assert!(!queued[0].held);
}

#[test]
fn an_agent_may_shorten_its_time_but_never_gain_any() {
    let mut h = ready();
    assert_eq!(limit(&mut h, Some(3600), false), None);
    assert_eq!(limit(&mut h, Some(7200), false), Some(Rejection::TimeLimit));
    assert_eq!(limit(&mut h, None, false), Some(Rejection::TimeLimit));
    assert_eq!(limit(&mut h, Some(600), false), None);
    let left = h.transcript().time_limit.unwrap().left(now_ms());
    assert!((598..=600).contains(&left), "{left}");
    // The slash command, too, when nobody vouches for who typed it.
    send(&mut h, "/timer off", None);
    assert!(h.transcript().time_limit.is_some());
    assert_eq!(limit(&mut h, Some(7200), true), None);
    assert_eq!(limit(&mut h, None, true), None);
    assert_eq!(h.transcript().time_limit, None);
    assert_eq!(limit(&mut h, Some(9), true), Some(Rejection::Other));
    assert_eq!(limit(&mut h, Some(u32::MAX), true), Some(Rejection::Other));
    // Nor can it undo a stop.
    limit(&mut h, Some(3600), true);
    h.session.tick(Instant::now() + HOUR);
    assert_eq!(limit(&mut h, Some(60), false), Some(Rejection::TimeLimit));
}

#[test]
fn setting_the_clock_back_gains_no_time() {
    let mut h = ready();
    limit(&mut h, Some(600), true);
    // The computer's clock goes back an hour: the end is that much further.
    h.session.transcript.time_limit.as_mut().unwrap().ends_ms += 3_600_000;
    assert_eq!(limit(&mut h, Some(1800), false), Some(Rejection::TimeLimit));
    // What the person adds counts from the time really left.
    h.command(1, Command::ExtendTimeLimit { seconds: 900 });
    let left = h.transcript().time_limit.unwrap().left(now_ms());
    assert!((1498..=1500).contains(&left), "{left}");
    assert_eq!(limit(&mut h, Some(300), false), None);
}

/// Opens the chat kept in `dir` again once its time was up, as a restore
/// does unless `headless`.
fn reopened(dir: &std::path::Path, reached: bool, headless: bool) -> Harness {
    let id = ThreadId::random();
    let mut h = kept(dir, id, None);
    let turn = prompt(&mut h, 1, "work");
    h.respond(turn, json!({"stopReason": "end_turn"}));
    limit(&mut h, Some(3600), true);
    drop(h);
    let file = dir.join(format!("time-limits-v1/{id}.json"));
    let ends_ms = now_ms() - 1000;
    let kept_limit = time_limit::TimeLimit { ends_ms, reached };
    std::fs::write(file, serde_json::to_vec(&kept_limit).unwrap()).unwrap();
    let mut h = harness_with(Config {
        choices: Some(vec![Agent::Claude, Agent::Codex]),
        cwd: kept::work(),
        exit_with_agent: headless,
        load: Some("s1".into()),
        thread: Some(kept::reopen(dir, id)),
        ..config()
    });
    h.session.start();
    // Before its session is open, it is not ended.
    h.session.tick(Instant::now());
    assert!(!h.session.take_kill());
    let initialize = h.last_request("initialize")["id"].as_i64().unwrap();
    let can = json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}});
    h.respond(initialize, can);
    let open = h.last_request("session/load")["id"].as_i64().unwrap();
    h.respond(open, json!({}));
    h
}

/// Its program would end with the agent, before the person could write.
#[test]
fn a_headless_chat_reopened_after_its_time_waits_with_its_agent() {
    for reached in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = reopened(dir.path(), reached, true);
        h.session.tick(Instant::now() + HOUR);
        assert!(!h.session.take_kill());
        let refused = send(&mut h, "carry on", None);
        assert_eq!(answer(&h, refused), Some(Rejection::TimeLimit));
        send(&mut h, "go on", person());
        assert!(h.prompts.borrow().iter().any(|text| text == "go on"));
    }
}

#[test]
fn a_chat_reopened_after_its_time_keeps_no_agent_running() {
    // Stopped before the program ended, or due while none ran.
    for reached in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = reopened(dir.path(), reached, false);
        assert!(h.transcript().time_limit.unwrap().reached);
        assert!(h.session.next_tick().unwrap() <= Instant::now());
        h.session.tick(Instant::now());
        assert!(h.session.take_kill());
        killed(&mut h);
        assert!(matches!(
            h.transcript().status,
            Status::Exited { restarts: true, .. }
        ));
        // The person's next message goes on in the same session.
        let id = CommandId::random();
        let launch = h.input(Input::Command {
            command: Command::Prompt {
                text: "go on".into(),
                attachments: vec![],
                origin: person(),
            },
            conn: ConnId(1),
            id,
        });
        assert!(matches!(launch, Flow::Launch { load: Some(ref s), .. } if s == "s1"));
        assert_eq!(h.transcript().time_limit, None);
    }
}

#[test]
fn a_person_who_writes_as_the_chat_reopens_keeps_its_agent() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = reopened(dir.path(), true, false);
    send(&mut h, "go on", person());
    h.session.tick(Instant::now() + HOUR);
    assert!(!h.session.take_kill());
    assert!(h.prompts.borrow().iter().any(|text| text == "go on"));
}

#[test]
fn an_agent_that_never_opens_its_session_is_ended_too() {
    let mut h = choosing();
    limit(&mut h, Some(3600), true);
    h.session.tick(Instant::now() + HOUR);
    h.session.ready = false;
    h.session.start();
    let now = Instant::now();
    h.session.tick(now);
    assert!(!h.session.take_kill());
    assert!(h.session.next_tick().unwrap() <= now + Duration::from_secs(30));
    h.session.tick(now + Duration::from_secs(31));
    assert!(h.session.take_kill());
}

#[test]
fn the_slash_command_sets_a_limit_and_sends_the_rest() {
    let mut h = ready();
    send(&mut h, "/timer 1h fix the flaky tests", person());
    assert_eq!(*h.prompts.borrow(), ["fix the flaky tests"]);
    let left = h.transcript().time_limit.unwrap().left(now_ms());
    assert!((3598..=3600).contains(&left), "{left}");
    send(&mut h, "/timer soon", person());
    assert!(h.notices().last().unwrap().1.contains("/timer off"));
    send(&mut h, "/timer off", person());
    assert_eq!(h.transcript().time_limit, None);
    assert_eq!(*h.prompts.borrow(), ["fix the flaky tests"]);
}

#[test]
fn a_restart_of_the_program_neither_forgets_nor_extends_it() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut h = kept(dir.path(), id, None);
    limit(&mut h, Some(3600), true);
    let before = h.transcript().time_limit;
    drop(h);
    let mut h = kept(dir.path(), id, Some("s1"));
    assert_eq!(h.transcript().time_limit, before);
    h.session.tick(Instant::now() + HOUR);
    drop(h);
    let mut h = kept(dir.path(), id, Some("s1"));
    assert!(h.transcript().time_limit.unwrap().reached);
    let refused = send(&mut h, "continue after the reboot", None);
    assert_eq!(answer(&h, refused), Some(Rejection::TimeLimit));
    drop(h);
    // One that cannot be read holds the chat rather than letting it run.
    let file = dir.path().join(format!("time-limits-v1/{id}.json"));
    std::fs::write(&file, "{").unwrap();
    let mut h = kept(dir.path(), id, Some("s1"));
    assert!(h.transcript().time_limit.unwrap().reached);
    send(&mut h, "go on", person());
    assert!(!file.exists());
    assert!(h.prompts.borrow().iter().any(|text| text == "go on"));
}

#[test]
fn news_waits_held_and_sending_it_starts_the_agent_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = stopped(dir.path());
    let news = CommandId::random();
    let woken = h
        .session
        .wake_with(news, "Automatic update", "A worker finished.", None);
    assert_eq!(woken, Ok(()));
    assert!(h.transcript().queued.iter().all(|row| row.held));
    assert!(matches!(h.transcript().status, Status::Exited { .. }));
    h.command(1, Command::SendNow { id: news });
    assert_eq!(h.transcript().time_limit, None);
    assert_eq!(h.transcript().status, Status::Starting);
    let row = h.transcript().queued.iter().find(|row| row.id == news);
    assert!(!row.unwrap().held);
}

/// The agent knows the chat's address and can say anything there.
#[test]
fn the_agent_cannot_pass_for_the_person() {
    let mut h = ready();
    agents_own(&mut h, 7);
    limit(&mut h, Some(3600), true);
    let lift = |h: &mut Harness, seconds| {
        let loosen = true;
        let id = h.command(7, Command::SetTimeLimit { seconds, loosen });
        answer(h, id)
    };
    let say = |h: &mut Harness, text: &str| {
        let (text, attachments, origin) = (text.into(), vec![], person());
        let prompt = Command::Prompt {
            text,
            attachments,
            origin,
        };
        let id = h.command(7, prompt);
        answer(h, id)
    };
    assert_eq!(lift(&mut h, None), Some(Rejection::TimeLimit));
    assert_eq!(lift(&mut h, Some(7200)), Some(Rejection::TimeLimit));
    say(&mut h, "/timer off");
    assert!(h.transcript().time_limit.is_some());
    assert_eq!(lift(&mut h, Some(600)), None, "it may shorten it");

    send(&mut h, "work", person());
    send(&mut h, "then this", person());
    h.session.tick(Instant::now() + HOUR);
    let held = h.transcript().queued[0].id;
    let id = h.command(7, Command::SendNow { id: held });
    assert_eq!(answer(&h, id), Some(Rejection::TimeLimit));
    assert_eq!(say(&mut h, "carry on"), Some(Rejection::TimeLimit));
    assert!(h.transcript().time_limit.unwrap().reached);
    assert!(h.transcript().queued[0].held);
}

#[test]
fn a_message_that_is_refused_lifts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = stopped(dir.path());
    let refused = |h: &mut Harness, command| {
        let id = h.command(1, command);
        assert!(answer(h, id).is_some());
        assert!(h.transcript().time_limit.unwrap().reached);
        assert!(matches!(h.transcript().status, Status::Exited { .. }));
    };
    let prompt = |text: String| Command::Prompt {
        text,
        attachments: vec![],
        origin: person(),
    };
    refused(&mut h, prompt("  ".into()));
    refused(
        &mut h,
        prompt("x".repeat(sheprd_chat_protocol::MAX_PROMPT_SIZE + 1)),
    );
    let gone = CommandId::random();
    refused(&mut h, Command::SendNow { id: gone });
    let news = CommandId::random();
    h.session.wake_with(news, "Update", "News.", None).unwrap();
    let row = h.transcript().queued[0].clone();
    let rows = (0..super::super::commands::MAX_QUEUED).map(|_| Queued {
        id: CommandId::random(),
        ..row.clone()
    });
    h.session.transcript.queued = rows.collect();
    refused(&mut h, prompt("no room for this".into()));
}

#[test]
fn more_time_counts_from_the_end_and_is_the_persons_to_give() {
    let mut h = ready();
    let extend = |h: &mut Harness, conn, seconds| {
        let id = h.command(conn, Command::ExtendTimeLimit { seconds });
        answer(h, id)
    };
    assert_eq!(extend(&mut h, 1, 900), Some(Rejection::Other));
    limit(&mut h, Some(3600), true);
    let ends = h.transcript().time_limit.unwrap().ends_ms;
    assert_eq!(extend(&mut h, 1, 900), None);
    let later = h.transcript().time_limit.unwrap().ends_ms;
    assert!(later.abs_diff(ends + 900_000) < 1000, "{later} {ends}");
    assert_eq!(extend(&mut h, 1, 0), Some(Rejection::Other));
    assert_eq!(extend(&mut h, 1, time_limit::MAX_SECONDS), None);
    let left = h.transcript().time_limit.unwrap().left(now_ms());
    assert!(left <= u64::from(time_limit::MAX_SECONDS), "{left}");
    agents_own(&mut h, 7);
    assert_eq!(extend(&mut h, 7, 900), Some(Rejection::TimeLimit));
    h.session.tick(Instant::now() + HOUR * 24 * 8);
    assert_eq!(extend(&mut h, 1, 900), Some(Rejection::TimeLimit));
    assert!(h.transcript().time_limit.unwrap().reached);
}

/// A chat with a custom agent keeps no queue on disk.
#[test]
fn held_prompts_outlast_the_agent_in_a_chat_that_keeps_nothing() {
    let mut h = ready();
    limit(&mut h, Some(3600), true);
    let turn = prompt(&mut h, 1, "work");
    send(&mut h, "then this", person());
    h.session.tick(Instant::now() + HOUR);
    send(&mut h, "one more thing", person());
    h.respond(turn, json!({"stopReason": "cancelled"}));
    h.session.tick(Instant::now() + HOUR);
    assert!(h.session.take_kill());
    killed(&mut h);
    let queued = h.transcript().queued.iter();
    let texts: Vec<_> = queued.map(|row| row.text.as_str()).collect();
    assert_eq!(texts, ["then this", "one more thing"]);
}

#[test]
fn only_the_person_restarts_the_agent_and_that_lifts_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = stopped(dir.path());
    agents_own(&mut h, 7);
    let id = h.command(7, Command::Restart);
    assert_eq!(answer(&h, id), Some(Rejection::TimeLimit));
    assert!(h.transcript().time_limit.unwrap().reached);
    let id = h.command(1, Command::Restart);
    assert_eq!(answer(&h, id), None);
    assert_eq!(h.transcript().time_limit, None);
    assert_eq!(h.transcript().status, Status::Starting);
}

#[test]
fn an_agent_still_to_start_does_not_once_the_time_is_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = stopped(dir.path());
    let written = |h: &mut Harness, text: &str| {
        h.input(Input::Command {
            command: Command::Prompt {
                text: text.into(),
                attachments: vec![],
                origin: person(),
            },
            conn: ConnId(1),
            id: CommandId::random(),
        })
    };
    let launch = written(&mut h, "carry on");
    assert!(matches!(launch, Flow::Launch { .. }));
    assert!(h.session.awaits(&launch));
    limit(&mut h, Some(3600), true);
    h.session.tick(Instant::now() + HOUR);
    h.session.tick(Instant::now() + HOUR);
    assert!(h.session.take_kill());
    h.session.nothing_to_kill();
    assert!(!h.session.awaits(&launch));
    assert!(matches!(
        h.transcript().status,
        Status::Exited { restarts: true, .. }
    ));
    assert!(h.transcript().queued.iter().all(|row| row.held));
    // The person's next message starts one.
    let next = written(&mut h, "now");
    assert!(matches!(next, Flow::Launch { .. }));
    assert!(h.session.awaits(&next));
}

#[test]
fn files_sent_with_the_slash_command_are_not_lost() {
    let mut h = ready();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, "x").unwrap();
    let with_file = |h: &mut Harness, text: &str| {
        let attachments = vec![Attachment {
            path: path.to_string_lossy().into_owned(),
        }];
        let id = h.command(
            1,
            Command::Prompt {
                text: text.into(),
                attachments,
                origin: person(),
            },
        );
        answer(h, id)
    };
    assert_eq!(with_file(&mut h, "/timer soon"), Some(Rejection::Other));
    assert!(h.session.turn.is_none());
    assert_eq!(with_file(&mut h, "/timer 1h"), None);
    assert!(h.transcript().time_limit.is_some());
    assert!(h.session.turn.is_some(), "the file goes as a prompt");
}

#[cfg(unix)]
#[test]
fn a_limit_that_cannot_be_taken_off_disk_says_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let id = ThreadId::random();
    let mut h = kept(dir.path(), id, None);
    limit(&mut h, Some(3600), true);
    let file = dir.path().join(format!("time-limits-v1/{id}.json"));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    limit(&mut h, None, true);
    assert_eq!(h.transcript().time_limit, None);
    let notices = h.notices();
    assert!(notices.last().unwrap().1.contains("is off, but returns"));
}
