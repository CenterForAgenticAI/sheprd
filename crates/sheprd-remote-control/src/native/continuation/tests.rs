use super::*;
use Boundary::BeforePrompt;
fn prefix(
    entries: &[Entry],
    through: EntryId,
    boundary: Boundary,
) -> Result<context::Context, ApiError> {
    let redact = sheprd_traces::redact::Redactor::new(None);
    thread::continuation::excerpt::prefix(entries, through, boundary, |text| redact.redact(text))
        .map_err(|e| ApiError::Invalid(e.message()))
}
use sheprd_chat_protocol::{Entry, EntryKind, TurnEnd, TurnSummary};

fn entry(id: u64, kind: EntryKind) -> Entry {
    Entry {
        id: EntryId(id),
        kind,
    }
}

fn done(end: TurnEnd) -> Entry {
    entry(
        4,
        EntryKind::Turn(TurnSummary {
            model: None,
            duration_ms: 9,
            ended_ms: Some(123),
            end,
            patch: Some("private patch".into()),
            tokens: None,
        }),
    )
}

#[test]
fn continuation_stops_at_exact_completed_boundary() -> Result<(), ApiError> {
    let mut entries = [
        entry(
            1,
            EntryKind::User {
                text: "question\n📎 private.file".into(),
                files: 1,
                guest: None,
                note: Some("system note".into()),
            },
        ),
        entry(
            2,
            EntryKind::Thought {
                text: "reasoning".into(),
            },
        ),
        entry(
            3,
            EntryKind::Agent {
                text: "answer".into(),
            },
        ),
        done(TurnEnd::Done),
        entry(
            5,
            EntryKind::Agent {
                text: "later".into(),
            },
        ),
    ];
    let ctx = prefix(&entries, EntryId(4), Boundary::Response { ended: 123 })?;
    assert_eq!(ctx.prompt, Some(EntryId(1)));
    assert_eq!(ctx.text, "User · question\n\nAgent · answer\n\n");
    assert!(prefix(&entries, EntryId(4), Boundary::Response { ended: 124 }).is_err());
    assert!(prefix(&entries, EntryId(5), Boundary::Response { ended: 123 }).is_err());
    for end in [TurnEnd::Cancelled, TurnEnd::Failed, TurnEnd::Limit] {
        entries[3] = done(end);
        assert!(prefix(&entries, EntryId(4), Boundary::Response { ended: 123 }).is_err());
    }
    Ok(())
}

#[test]
fn continuation_bounds_the_preview_without_dropping_the_selected_reply() -> Result<(), ApiError> {
    let entries = [
        entry(
            3,
            EntryKind::Agent {
                text: format!("{}final", "🍀\n".repeat(9200)),
            },
        ),
        done(TurnEnd::Done),
    ];
    let ctx = prefix(&entries, EntryId(4), Boundary::Response { ended: 123 })?;
    assert!(ctx.text.ends_with("final\n\n"));
    assert!(ctx.omitted > 0);
    assert!(context::quote(&ctx.text)?.len() <= thread::continuation::MAX_QUOTE);
    Ok(())
}

#[test]
fn continuation_only_consumes_a_preview_once_on_its_device()
-> Result<(), Box<dyn std::error::Error>> {
    let requests = Requests::default();
    let phone = DeviceId("phone".into());
    let plan = || Plan {
        baseline: None,
        checkout: None,
        workspace: "w".into(),
        folder: "/w".into(),
        source: None,
        parent: None,
        fork: None,
        original: Agent::Claude,
        resume: Some(("session".into(), "/w".into())),
        context: context::Context::default(),
        agents: vec![Agent::Claude],
    };
    assert!(Mode::WorktreeTurn.files(&plan()).is_err());
    assert!(Mode::WorktreeCurrent.files(&plan()).is_err());
    assert!(Mode::Context.files(&plan())?.is_none());
    let ticket = || -> Result<Uuid, Box<dyn std::error::Error>> {
        let reply = requests.remember(phone.clone(), plan())?;
        Ok(serde_json::from_value(reply["ticket"].clone())?)
    };
    let id = ticket()?;
    let other = DeviceId("other".into());
    assert!(requests.status(&other, id).is_err());
    assert!(requests.begin(&other, id, Mode::Resume).is_err());
    assert!(requests.begin(&phone, id, Mode::Resume)?.is_some());
    assert!(requests.begin(&phone, id, Mode::Resume)?.is_none());
    assert!(requests.begin(&phone, ticket()?, Mode::Resume).is_err());
    assert_eq!(requests.status(&phone, id)?["state"], "opening");
    Ok(())
}

#[test]
fn continuation_native_fork_requires_the_current_idle_session() {
    let mut thread = thread::Thread::new(ThreadId::random(), Agent::Codex);
    let point = CodexPoint {
        through: EntryId(9),
        session: Uuid::new_v4(),
        turn: Uuid::new_v4(),
    };
    let session = point.session.to_string();
    thread.opened(&session);
    thread.codex_points.push(point);
    assert_eq!(
        provider_point(&thread, &Status::Idle, &session, point.through),
        Some(point)
    );
    assert_eq!(
        provider_point(&thread, &Status::Working, &session, point.through),
        None
    );
    assert_eq!(
        provider_point(&thread, &Status::Idle, &session, EntryId(8)),
        None
    );
    thread.switch(Agent::Claude, Some(EntryId(10)));
    assert_eq!(
        provider_point(&thread, &Status::Idle, &session, point.through),
        None
    );
}

#[test]
fn continuation_marks_only_the_latest_reply_when_shortened() -> Result<(), ApiError> {
    let agent = |id, text| entry(id, EntryKind::Agent { text });
    let exact = "🌴".repeat(2000 - "Agent · ".chars().count());
    let preview =
        |entries: &[Entry]| prefix(entries, EntryId(4), Boundary::Response { ended: 123 });
    let full = preview(&[agent(1, exact.clone()), done(TurnEnd::Done)])?;
    assert!(!full.latest_truncated);
    let long = agent(1, format!("{exact}more"));
    let shortened = preview(&[long.clone(), done(TurnEnd::Done)])?;
    assert!(shortened.latest_truncated);
    assert_eq!(shortened.latest, full.latest);
    assert!(shortened.text.contains("more"));
    let next = preview(&[long, agent(2, "short".into()), done(TurnEnd::Done)])?;
    assert!(!next.latest_truncated);
    assert_eq!(next.latest, "Agent · short");
    Ok(())
}

#[test]
fn continuation_history_only_opens_the_current_session_after_a_switch() {
    use sheprd_chat_protocol::{SessionInfo, Transcript, thread::Thread};

    let mut thread = Thread::new(ThreadId::random(), Agent::Claude);
    thread.opened("old");
    thread.switch(Agent::Codex, Some(EntryId(3)));
    thread.opened("new");
    let mut transcript = Transcript {
        thread: Some(thread),
        session: Some(SessionInfo {
            restored_entries: Default::default(),
            id: "new".into(),
            can_steer: false,
            continued: None,
            cwd: None,
            title: None,
        }),
        ..Default::default()
    };
    assert!(!history::is_current(&transcript, "old"));
    assert!(history::is_current(&transcript, "new"));
    transcript.session = None;
    assert!(!history::is_current(&transcript, "new"));
}

#[test]
fn isolated_modes_use_prompt_identity_and_never_guess_the_files() -> anyhow::Result<()> {
    let user = |id| {
        entry(
            id,
            EntryKind::User {
                text: "prompt".into(),
                files: 0,
                guest: None,
                note: None,
            },
        )
    };
    let entries = [
        user(1),
        user(2),
        entry(
            3,
            EntryKind::Agent {
                text: "done".into(),
            },
        ),
        done(TurnEnd::Done),
        user(5),
    ];
    let parent = ThreadId::random();
    let source = |boundary| LiveSource {
        boundary,
        pane: "p".into(),
        cwd: "/w".into(),
        root: "/w".into(),
    };
    let response = Boundary::Response { ended: 123 };
    let mut plan = Plan {
        baseline: None,
        checkout: Some(sheprd_vcs::git::claim::Resolved {
            toplevel: "/w".into(),
            common_dir: "/w/.git".into(),
            git_dir: "/w/.git".into(),
            branch: "main".into(),
        }),
        workspace: "w".into(),
        folder: "/w".into(),
        source: Some(source(response)),
        parent: Some(Parent {
            thread: parent,
            through: EntryId(4),
        }),
        fork: None,
        original: Agent::Claude,
        resume: None,
        context: prefix(&entries, EntryId(4), response)?,
        agents: vec![Agent::Claude],
    };
    let turn: Mode = serde_json::from_str(r#""worktree_turn""#)?;
    let current: Mode = serde_json::from_str(r#""worktree_current""#)?;
    let Some(Files::After(key)) = turn.files(&plan)? else {
        anyhow::bail!("missing turn")
    };
    assert_eq!(key.chat, Uuid::parse_str(&parent.to_string())?.as_u128());
    assert_eq!(key.entry, 1);
    assert!(Mode::WorktreeBefore.files(&plan).is_err());
    plan.source = Some(source(BeforePrompt));
    plan.context = prefix(&entries, EntryId(2), BeforePrompt)?;
    assert!(turn.files(&plan).is_err());
    assert!(Mode::Status.files(&plan).is_err());
    assert!(Mode::WorktreeBefore.files(&plan).is_err());
    plan.baseline = Some("expected".into());
    let Some(Files::Before(key, commit)) = Mode::WorktreeBefore.files(&plan)? else {
        anyhow::bail!("missing baseline")
    };
    assert_eq!(key.entry, 2);
    assert_eq!(commit, "expected");
    plan.source = Some(source(Boundary::Prompt));
    plan.context = prefix(&entries, EntryId(2), Boundary::Prompt)?;
    assert!(plan.context.draft.is_none());
    assert_eq!(plan.context.text.matches("User · prompt").count(), 2);
    assert!(Mode::Context.files(&plan)?.is_none());
    assert!(Mode::Status.files(&plan).is_err());
    assert!(current.files(&plan).is_err());
    plan.source = Some(source(response));
    plan.context = context::Context::default();
    assert!(turn.files(&plan).is_err());
    assert!(matches!(current.files(&plan)?, Some(Files::CurrentTracked)));
    plan.checkout = None;
    assert!(current.files(&plan).is_err());
    Ok(())
}

#[test]
fn editing_stops_before_the_exact_prompt_even_inside_a_turn() -> anyhow::Result<()> {
    let user = |id, text: &str, files, guest| {
        entry(
            id,
            EntryKind::User {
                text: text.to_owned(),
                files,
                guest,
                note: Some("private note".into()),
            },
        )
    };
    let entries = [
        user(1, "first", 0, None),
        entry(
            2,
            EntryKind::Agent {
                text: "earlier".into(),
            },
        ),
        user(3, "edit\n  me\n📎 private.png", 1, None),
        entry(
            4,
            EntryKind::Agent {
                text: "excluded reply".into(),
            },
        ),
        user(5, "later", 0, None),
    ];
    let first = prefix(&entries, EntryId(1), BeforePrompt)?;
    assert_eq!(first.draft.as_deref(), Some("first"));
    assert!(first.text.is_empty());
    let steer = prefix(&entries, EntryId(3), BeforePrompt)?;
    assert_eq!(steer.prompt, Some(EntryId(3)));
    assert_eq!(steer.draft.as_deref(), Some("edit\n  me"));
    assert_eq!(steer.text, "User · first\n\nAgent · earlier\n\n");
    assert!(prefix(&entries, EntryId(2), BeforePrompt).is_err());
    assert!(prefix(&entries, EntryId(99), BeforePrompt).is_err());
    let guest = user(
        1,
        "other",
        0,
        Some(sheprd_chat_protocol::Guest::new("Guest", "chat")),
    );
    assert!(prefix(&[guest], EntryId(1), BeforePrompt).is_err());
    Ok(())
}

#[test]
fn live_chat_keeps_its_own_directory_inside_the_workspace() -> anyhow::Result<()> {
    let workspace = tempfile::tempdir()?;
    let root = workspace.path().canonicalize()?;
    let nested = root.join("nested");
    std::fs::create_dir(&nested)?;
    for cwd in [&root, &nested] {
        let source = LiveSource::bind("p".into(), &root, cwd.clone(), BeforePrompt)?;
        assert_eq!(&source.cwd, cwd);
        assert_eq!(source.root, root);
    }
    let other = tempfile::tempdir()?;
    assert!(LiveSource::bind("p".into(), other.path(), nested, BeforePrompt).is_err());
    Ok(())
}

#[test]
fn preview_and_completion_use_private_thread_ids_across_backends() -> anyhow::Result<()> {
    use sheprd_chat_protocol::{SessionInfo, Transcript, thread::Thread};

    let snapshot = |thread, session: &str| Transcript {
        thread: Some(thread),
        session: Some(SessionInfo {
            id: session.to_owned(),
            restored_entries: [(EntryId(31), EntryId(143))].into(),
            can_steer: false,
            title: None,
            cwd: None,
            continued: None,
        }),
        status: Status::Idle,
        ..Transcript::new("Codex")
    };
    let source = Chat::dummy_for_test("core:original");
    let id = ThreadId::random();
    source.receive_test_snapshot(snapshot(Thread::new(id, Agent::Codex), "original"));
    assert!(source.view().transcript.thread.is_none());
    assert!(selection(&source, "stale", EntryId(143), BeforePrompt).is_err());
    let selected = selection(&source, "original", EntryId(143), BeforePrompt)?;
    assert_eq!(
        selected.parent,
        Parent {
            thread: id,
            through: EntryId(31)
        }
    );
    assert_eq!(selected.original, Agent::Codex);

    let ticket = ThreadId::random();
    let expected = Continuation::New(ticket);
    let daemon = ThreadId::random();
    for (pane, destination) in [
        ("core:new".to_owned(), ticket),
        (format!("sheprd:chat:{daemon}"), daemon),
    ] {
        let child = Chat::dummy_for_test(&pane);
        let mut thread = Thread::new(destination, Agent::Codex);
        thread.parent = Some(selected.parent.clone());
        child.receive_test_snapshot(snapshot(thread, "child"));
        assert!(child.view().transcript.thread.is_none());
        assert!(destination_matches(
            &child,
            &pane,
            &expected,
            Some(&selected.parent)
        ));
        assert!(!destination_matches(&child, &pane, &expected, None));
        assert!(!destination_matches(
            &child,
            &format!("sheprd:chat:{id}"),
            &expected,
            Some(&selected.parent)
        ));
    }
    Ok(())
}

#[test]
fn history_search_accepts_old_clients_and_a_query() -> anyhow::Result<()> {
    let old: Request = serde_json::from_value(json!({"action":"history","workspace":"app"}))?;
    assert!(matches!(
        old,
        Request::History {
            query: None,
            closed: false,
            ..
        }
    ));
    let new: Request =
        serde_json::from_value(json!({"action":"history","workspace":"app","query":"a prompt"}))?;
    let recent: Request =
        serde_json::from_value(json!({"action":"history","workspace":"app","closed":true}))?;
    assert!(matches!(recent, Request::History { closed: true, .. }));
    assert!(matches!(new,Request::History{query:Some(text),..} if text=="a prompt"));
    Ok(())
}

#[test]
fn prompt_preview_is_distinct_from_a_completed_response() -> anyhow::Result<()> {
    let request: Request = serde_json::from_value(json!({
        "action":"prompt", "pane":"core:t7","session":"source","through":42
    }))?;
    assert!(matches!(
        request,
        Request::Prompt {
            through: EntryId(42),
            ..
        }
    ));
    assert!(
        serde_json::from_value::<Request>(json!({
            "action":"response","pane":"core:t7","session":"source","through":42
        }))
        .is_err()
    );
    Ok(())
}

#[test]
fn prompt_follows_the_saved_checkout_and_detects_a_move() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let id = ThreadId::random();
    let worktree = dir.path().join("feature");
    std::fs::create_dir(&worktree)?;
    let mut record = thread::Record {
        cwd: worktree.clone(),
        thread: thread::Thread::new(id, Agent::Codex),
        created_ms: 1,
        updated_ms: 1,
        title: "test".into(),
    };
    record.write(dir.path())?;
    let selected =
        LiveSource::read_from(dir.path(), "pane".into(), dir.path(), id, Boundary::Prompt)?.cwd;
    assert_eq!(selected, worktree.canonicalize()?);
    record.cwd = dir.path().to_owned();
    record.write(dir.path())?;
    assert_ne!(
        LiveSource::read_from(dir.path(), "pane".into(), dir.path(), id, Boundary::Prompt)?.cwd,
        selected
    );
    Ok(())
}
