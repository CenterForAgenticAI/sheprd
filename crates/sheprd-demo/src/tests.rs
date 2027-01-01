//! The demo core against the app's own herdr-core client: whatever the app
//! asks of a real core, it must be able to ask of this one.

use super::*;
use sheprd_backend::{AgentStatus, Backend};
use sheprd_core_client::{Core, CoreBackend, Endpoint, event::Notice, wire};
use std::time::{Duration, Instant};

struct Demo {
    _dir: tempfile::TempDir,
    server: Server,
    endpoint: Endpoint,
}

#[cfg(unix)]
fn demo() -> Demo {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("core.sock");
    let host = Host {
        name: "demo-studio".into(),
        scene: Scene::Studio,
        projects: dir.path().join("projects"),
        chats: Some(dir.path().join("acp")),
    };
    let server = Server::start(&host, &socket, Journal::default()).unwrap();
    Demo {
        _dir: dir,
        server,
        endpoint: Endpoint {
            socket,
            session: "demo".into(),
        },
    }
}

#[cfg(unix)]
#[test]
fn the_client_accepts_the_hello_and_lists_agents_of_several_kinds() {
    let demo = demo();
    let core = Core::connect(&demo.endpoint).unwrap();
    assert_eq!(core.hello().core.name, "demo-studio");
    let backend = CoreBackend::new(core, 100);
    let terminals = backend.terminals().unwrap();
    let kinds: Vec<_> = terminals
        .iter()
        .filter_map(sheprd_core_client::agent_kind)
        .map(|kind| kind.name())
        .collect();
    for expected in ["claude", "codex", "opencode", "cursor", "pi"] {
        assert!(
            kinds.contains(&expected),
            "{expected} missing from {kinds:?}"
        );
    }
    let statuses: Vec<_> = terminals.iter().map(|info| info.agent).collect();
    assert!(statuses.contains(&AgentStatus::Working));
    assert!(statuses.contains(&AgentStatus::Done));
    assert!(statuses.contains(&AgentStatus::Blocked));
}

#[cfg(unix)]
#[test]
fn the_shared_workspaces_name_every_project_and_only_known_terminals() {
    let demo = demo();
    let core = Core::connect(&demo.endpoint).unwrap();
    let (spaces, version) = sheprd_core_client::spaces::read(&core).unwrap();
    assert!(version > 0);
    let labels: Vec<_> = spaces
        .workspaces()
        .iter()
        .map(|w| w.label.as_str())
        .collect();
    assert_eq!(labels, Scene::Studio.projects());
    let listed: Vec<String> = core
        .list(false)
        .unwrap()
        .terminals
        .into_iter()
        .map(|terminal| terminal.address)
        .collect();
    for tab in spaces.tabs() {
        for terminal in tab.panes.terminals() {
            assert!(listed.contains(&terminal.as_str().to_owned()));
        }
    }
}

#[cfg(unix)]
#[test]
fn an_attached_terminal_paints_its_screen_and_keys_reach_the_journal() {
    let demo = demo();
    let core = Core::connect(&demo.endpoint).unwrap();
    let attachment = core
        .attach(&wire::Attach {
            cols: 80,
            rows: 24,
            terminal: "t2",
            ..wire::Attach::default()
        })
        .unwrap();
    let chunk = read_until(
        |bytes| contains(bytes, b"cargo test"),
        || attachment.read(Duration::from_millis(200)).unwrap().bytes,
    );
    assert!(contains(&chunk, b"cargo test"));
    attachment.write(b"ls\r").unwrap();
    wait_for(|| {
        demo.server
            .journal()
            .deliveries()
            .iter()
            .any(|entry| entry.effect == Effect::Keys && entry.detail.contains("ls"))
    });
}

#[cfg(unix)]
#[test]
fn a_prompt_and_a_run_are_recorded_not_done() {
    let demo = demo();
    let core = Core::connect(&demo.endpoint).unwrap();
    let mut events = core.subscribe().unwrap();
    core.send(&wire::SendText {
        terminal: "t1",
        text: "Also add a test",
        ..wire::SendText::default()
    })
    .unwrap();
    let argv = vec!["claude".to_owned()];
    let started = core
        .run(&wire::Run {
            argv: &argv,
            cwd: Some("/demo/acme-api"),
            ..wire::Run::default()
        })
        .unwrap();
    let effects: Vec<_> = demo
        .server
        .journal()
        .deliveries()
        .into_iter()
        .map(|entry| (entry.effect, entry.detail))
        .collect();
    assert!(
        effects
            .iter()
            .any(|(effect, detail)| *effect == Effect::Send && detail.contains("Also add a test"))
    );
    assert!(
        effects
            .iter()
            .any(|(effect, detail)| *effect == Effect::Run && detail.contains("`claude`"))
    );
    let mut created = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !created && Instant::now() < deadline {
        created = events.next(Duration::from_millis(200)).unwrap().iter().any(
            |notice| matches!(notice, Notice::Event(event) if event.terminal == started.address),
        );
    }
    assert!(created, "no created event for {}", started.address);
}

#[cfg(unix)]
#[test]
fn a_stale_layout_write_is_refused_as_a_conflict() {
    let demo = demo();
    let core = Core::connect(&demo.endpoint).unwrap();
    let doc = core.doc_get(sheprd_session::spaces::DOC).unwrap();
    let stale = doc.version - 1;
    let refused = core
        .doc_set(sheprd_session::spaces::DOC, &doc.value, stale)
        .unwrap_err();
    assert!(
        matches!(&refused, sheprd_core_client::Error::Refused { kind: Some(kind), .. } if kind == "conflict"),
        "{refused:?}"
    );
    core.doc_set(sheprd_session::spaces::DOC, &doc.value, doc.version)
        .unwrap();
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn read_until(done: impl Fn(&[u8]) -> bool, mut read: impl FnMut() -> Vec<u8>) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut all = Vec::new();
    while !done(&all) && Instant::now() < deadline {
        all.extend(read());
    }
    all
}

fn wait_for(done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
#[test]
fn every_scene_serves_over_a_socket_pair_with_agents_and_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let scenes = Preset::ALL.into_iter().flat_map(Preset::scenes);
    for scene in scenes {
        let host = Host {
            name: scene.host().into(),
            scene: scene.clone(),
            projects: dir.path().join(scene.host()),
            chats: None,
        };
        let server = Server::new(&host, Journal::default()).unwrap();
        let core = Core::over_stream(server.connect().unwrap()).unwrap();
        assert_eq!(core.hello().core.name, scene.host());
        let backend = CoreBackend::new(core, 100);
        let agents = backend
            .terminals()
            .unwrap()
            .iter()
            .filter(|info| sheprd_core_client::agent_kind(info).is_some())
            .count();
        assert!(agents >= 2, "{scene:?} has {agents} agents");
        let (spaces, _) = sheprd_core_client::spaces::read(backend.core()).unwrap();
        let labels: Vec<_> = spaces
            .workspaces()
            .iter()
            .map(|w| w.label.as_str())
            .collect();
        assert_eq!(labels, scene.projects());
    }
}

#[cfg(unix)]
#[test]
fn a_chat_serves_its_transcript_and_records_prompts_and_answers() {
    use sheprd_chat_protocol::{
        ClientKind, ClientMessage, Command, CommandId, REVISION, ServerMessage, VERSION,
        read_frame, write_frame,
    };
    let demo = demo();
    let core = Core::connect(&demo.endpoint).unwrap();
    let chats: Vec<_> = core
        .list(false)
        .unwrap()
        .terminals
        .into_iter()
        .filter_map(|terminal| terminal.labels.get(sheprd_chat_protocol::TOKEN).cloned())
        .collect();
    assert_eq!(chats.len(), 2, "the studio's Claude and Codex are chats");
    let id: sheprd_chat_protocol::EndpointId = chats[0].parse().unwrap();
    let socket = sheprd_chat_protocol::endpoint_path(&demo._dir.path().join("acp"), &id);
    let mut stream = std::os::unix::net::UnixStream::connect(socket).unwrap();
    write_frame(
        &mut stream,
        &ClientMessage::Hello {
            client: ClientKind::Gui,
            revision: REVISION,
            since: None,
            version: VERSION,
            drafts: false,
            auth: false,
            initial_tail: 0,
            lazy_media: false,
            viewed: false,
            reports: false,
            roles: false,
        },
    )
    .unwrap();
    let welcome: ServerMessage = read_frame(&mut stream).unwrap().unwrap();
    assert!(matches!(
        welcome,
        ServerMessage::Welcome {
            version: VERSION,
            ..
        }
    ));
    let ServerMessage::Snapshot { transcript, .. } = read_frame(&mut stream).unwrap().unwrap()
    else {
        panic!("no snapshot");
    };
    assert!(transcript.entries.len() >= 3, "the earlier turn is there");
    let asked = CommandId::random();
    write_frame(
        &mut stream,
        &ClientMessage::Command {
            command: Command::Prompt {
                text: "Also log blocked tries".into(),
                attachments: Vec::new(),
                origin: None,
            },
            id: asked,
        },
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < deadline, "no ack");
        if let ServerMessage::Ack { id, rejected } = read_frame(&mut stream).unwrap().unwrap() {
            assert_eq!((id, rejected), (asked, None));
            break;
        }
    }
    assert!(demo.server.journal().deliveries().iter().any(|entry| {
        entry.effect == Effect::Send && entry.detail.contains("Also log blocked tries")
    }));
}

/// Each preset's agents, counted as terminal (CLI) agents and chats (ACP).
#[cfg(unix)]
fn census(preset: Preset) -> (usize, usize) {
    let dir = tempfile::tempdir().unwrap();
    let (mut cli, mut acp) = (0, 0);
    for (index, scene) in preset.scenes().into_iter().enumerate() {
        let host = Host {
            name: scene.host().into(),
            scene: scene.clone(),
            projects: dir.path().join(scene.host()),
            chats: (index == 0).then(|| dir.path().join("acp")),
        };
        let server = Server::new(&host, Journal::default()).unwrap();
        let core = Core::over_stream(server.connect().unwrap()).unwrap();
        for terminal in core.list(false).unwrap().terminals {
            if terminal.labels.contains_key(sheprd_chat_protocol::TOKEN) {
                acp += 1;
            } else if terminal.status.is_some() {
                cli += 1;
            }
        }
    }
    (cli, acp)
}

#[cfg(unix)]
#[test]
fn every_preset_shows_both_terminal_agents_and_chats_and_grows() {
    let starter = census(Preset::Starter);
    assert_eq!(starter, (1, 1), "a first look: one of each");
    let team = census(Preset::Team);
    let warrior = census(Preset::Warrior);
    assert!(team.0 > starter.0 && team.1 > starter.1, "{team:?}");
    assert!(warrior.0 + warrior.1 >= 40, "{warrior:?}");
    assert!(warrior.1 > team.1, "{warrior:?}");
    assert_eq!(Preset::Warrior.scenes().len(), 8);
    assert_eq!(Preset::Stress.scenes().len(), 12);
    for preset in Preset::ALL {
        assert_eq!(Preset::parse(preset.name()), Some(preset));
    }
}

#[test]
fn demo_repos_initialize_with_gix_and_beads_marker() {
    let dir = tempfile::tempdir().unwrap();
    let repo_dir = dir.path().join("acme-api");
    repos::init_demo_repo(&repo_dir, "acme-api").unwrap();
    let repo = gix::open(&repo_dir).unwrap();
    let remote = repo.find_remote("origin").unwrap();
    let url = remote
        .url(gix::remote::Direction::Fetch)
        .unwrap()
        .to_bstring()
        .to_string();
    assert!(url.contains("github.com/acme/acme-api.git"), "{url}");
    assert!(repo_dir.join(".beads").join("metadata.json").is_file());
    let head = std::fs::read_to_string(repo_dir.join(".git").join("HEAD")).unwrap();
    assert!(head.contains("feat/rate-limit-middleware"), "{head}");
}

#[test]
fn demo_github_and_beads_answer_reads_and_journal_mutations() {
    let journal = Journal::default();
    let gh = github::DemoGitHub::new("demo-studio", journal.clone(), true);
    let github::Reply::Json(200, user) = gh.handle("GET", "/user", None) else {
        panic!("expected user json");
    };
    assert_eq!(user["login"], "demo-engineer");

    let alerts_query = serde_json::json!({
        "query": "query($owner: String!, $repo: String!) { repository(owner: $owner, name: $repo) { hasVulnerabilityAlertsEnabled vulnerabilityAlerts(first: 100, states: OPEN) { totalCount nodes { number } } } }",
        "variables": { "owner": "acme", "repo": "acme-api" }
    });
    let github::Reply::Json(200, alerts) = gh.handle("POST", "/graphql", Some(&alerts_query))
    else {
        panic!("expected alerts json");
    };
    assert!(
        alerts["data"]["repository"]["vulnerabilityAlerts"]["totalCount"]
            .as_u64()
            .unwrap()
            >= 1
    );

    let github::Reply::Json(200, merged) =
        gh.handle("PUT", "/repos/acme/acme-api/pulls/142/merge", None)
    else {
        panic!("expected merge json");
    };
    assert_eq!(merged["merged"], true);
    assert_eq!(journal.deliveries_of(Effect::PrAction).len(), 1);

    let beads = beads::DemoBeads::new("demo-studio", journal.clone());
    let (list, blocked) = beads.sync("/demo/acme-api");
    let list_json: serde_json::Value = serde_json::from_slice(&list).unwrap();
    let blocked_json: serde_json::Value = serde_json::from_slice(&blocked).unwrap();
    assert_eq!(list_json.as_array().unwrap().len(), 4);
    assert_eq!(blocked_json.as_array().unwrap().len(), 1);
    assert!(beads.claim("/demo/acme-api", "acme-102").is_some());
    beads.delete("/demo/acme-api", "acme-104");
    assert_eq!(journal.deliveries_of(Effect::BeadsAction).len(), 2);
}

#[test]
fn demo_traces_seed_writes_claude_and_codex_jsonl() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let projects_dir = dir.path().join("projects");
    let projects = vec!["acme-api".to_owned(), "acme-web".to_owned()];
    traces::seed(&home, &projects_dir, &projects).unwrap();
    let claude = home
        .join(".claude")
        .join("projects")
        .join("-demo-acme-api")
        .join("demo-claude-00.jsonl");
    assert!(claude.is_file());
    let text = std::fs::read_to_string(&claude).unwrap();
    assert!(text.ends_with('\n'));
    for line in text.lines() {
        let parsed: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(parsed["timestamp"].is_string());
    }
}

#[test]
fn manual_clock_set_state_stats_and_toml_scenarios_work() {
    let toml_text = r#"
name = "custom-shot"
seed = 123
tps = 30
failing_pr_checks = true

[[hosts]]
name = "demo-studio"

[[hosts.projects]]
name = "acme-api"

[[hosts.projects.agents]]
kind = "claude"
task = "Inspect burst window"
state = "blocked"
chat = false
"#;
    let parsed = ScenarioFile::from_toml(toml_text).unwrap();
    assert_eq!(parsed.name, "custom-shot");
    assert!(parsed.failing_pr_checks);
    assert_eq!(parsed.hosts.len(), 1);

    let dir = tempfile::tempdir().unwrap();
    let opts = LaunchOptions {
        preset: Preset::Starter,
        scenario: Some("pr-failing-checks".to_owned()),
        seed: 7,
        seed_explicit: true,
        hosts: None,
        agents: None,
        tps: Some(20),
        clock: ClockMode::Manual,
        bare: true,
    };
    let resolved = Preset::resolve(&opts).unwrap();
    assert!(resolved.failing_pr_checks);
    assert_eq!(resolved.scenes.len(), 1);
    assert_eq!(resolved.options.tps, Some(20));
    assert_eq!(resolved.options.seed, 7);

    // Built-in `tour` applies its `tps = 24` when CLI did not set `--tps`.
    let tour_opts = LaunchOptions {
        scenario: Some("tour".to_owned()),
        ..Default::default()
    };
    let tour_resolved = Preset::resolve(&tour_opts).unwrap();
    assert_eq!(tour_resolved.options.tps, Some(24));

    let host = Host {
        name: resolved.scenes[0].host().to_owned(),
        scene: resolved.scenes[0].clone(),
        projects: dir.path().join(resolved.scenes[0].host()),
        chats: None,
    };
    let server = Server::new_with_options(&host, Journal::default(), &resolved.options).unwrap();
    assert_eq!(server.stats().ticks, 0);
    assert_eq!(server.tick(3), 3);
    assert_eq!(server.stats().ticks, 3);
    let matched = server.set_agent_state("all", AgentState::Failed);
    assert!(matched >= 1);

    let scaled = LaunchOptions {
        hosts: Some(3),
        agents: Some(9),
        seed: 42,
        ..Default::default()
    };
    let s1 = Preset::resolve(&scaled).unwrap().scenes;
    let s2 = Preset::resolve(&scaled).unwrap().scenes;
    assert_eq!(s1, s2, "same seed must produce identical scenarios");
    assert_eq!(s1.len(), 3);
}

#[test]
fn scenario_rejects_path_traversal_and_unsafe_names() {
    for bad in [
        "../../escape",
        "/tmp/pwned",
        "a/b",
        "a\\b",
        ".hidden",
        "..",
        "",
    ] {
        let toml_text = format!(
            r#"
name = "evil"
[[hosts]]
name = "demo-studio"
[[hosts.projects]]
name = "{}"
"#,
            bad.replace('\\', "\\\\")
        );
        assert!(
            ScenarioFile::from_toml(&toml_text).is_err(),
            "project name {bad:?} must be rejected"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    assert!(repos::init_demo_repo(&dir.path().join("x"), "../escape").is_err());
}

#[test]
fn github_graphql_merge_and_conversation_and_beads_claims_work() {
    let journal = Journal::default();
    let gh = github::DemoGitHub::new("demo-studio", journal.clone(), false);

    // GraphQL mergePullRequest updates state and returns the PR URL for identity checks.
    let merge_req = serde_json::json!({
        "query": "mutation($id: ID!) { mergePullRequest(input: {pullRequestId: $id}) { pullRequest { state url } } }",
        "variables": { "id": "PR_demo_acme-api_142" }
    });
    let github::Reply::Json(200, merge_reply) = gh.handle("POST", "/graphql", Some(&merge_req))
    else {
        panic!("expected merge reply");
    };
    assert_eq!(
        merge_reply["data"]["mergePullRequest"]["pullRequest"]["state"],
        "MERGED"
    );
    assert_eq!(
        merge_reply["data"]["mergePullRequest"]["pullRequest"]["url"],
        "https://github.com/acme/acme-api/pull/142"
    );

    // Add a comment and confirm CONVERSATION_QUERY returns seeded + new comments, reviews, and threads.
    let comment_req = serde_json::json!({
        "query": "mutation($subject: ID!, $body: String!) { addComment(input: {subjectId: $subject, body: $body}) { commentEdge { node { url } } } }",
        "variables": { "subject": "PR_demo_acme-api_142", "body": "Ship it!" }
    });
    let github::Reply::Json(200, comment_reply) = gh.handle("POST", "/graphql", Some(&comment_req))
    else {
        panic!("expected comment reply");
    };
    assert!(
        comment_reply["data"]["addComment"]["commentEdge"]["node"]["url"]
            .as_str()
            .unwrap()
            .starts_with("https://github.com/acme/acme-api/pull/142#issuecomment-")
    );

    let conv_req = serde_json::json!({
        "query": "query($owner: String!, $repo: String!, $number: Int!) { repository(owner: $owner, name: $repo) { pullRequest(number: $number) { id state comments(last: 20) { nodes { body } } reviews(last: 20) { nodes { state } } reviewThreads(last: 20) { nodes { path } } } } }",
        "variables": { "owner": "acme", "repo": "acme-api", "number": 142 }
    });
    let github::Reply::Json(200, conv_reply) = gh.handle("POST", "/graphql", Some(&conv_req))
    else {
        panic!("expected conversation reply");
    };
    let pr = &conv_reply["data"]["repository"]["pullRequest"];
    assert_eq!(pr["state"], "MERGED");
    let comments = pr["comments"]["nodes"].as_array().unwrap();
    assert_eq!(comments.len(), 3);
    assert_eq!(comments[2]["body"], "Ship it!");
    assert!(!pr["reviews"]["nodes"].as_array().unwrap().is_empty());
    assert!(!pr["reviewThreads"]["nodes"].as_array().unwrap().is_empty());

    // Beads claim refuses replacing seeded owner `claude` until released.
    let beads = beads::DemoBeads::new("demo-studio", journal);
    assert!(beads.claim("/demo/acme-api", "acme-101").is_none());
    beads.release("/demo/acme-api", "acme-101", "claude");
    assert_eq!(
        beads.claim("/demo/acme-api", "acme-101").as_deref(),
        Some("demo-engineer")
    );
}

#[test]
fn custom_chat_uses_configured_agent_and_matches_set_agent_state() {
    let dir = tempfile::tempdir().unwrap();
    let chats = dir.path().join("chats");
    std::fs::create_dir_all(&chats).unwrap();
    let spec = HostSpec {
        name: "demo-studio".to_owned(),
        projects: vec![ProjectSpec {
            name: "acme-api".to_owned(),
            agents: vec![AgentSpec {
                kind: "codex".to_owned(),
                task: "Audit retry budget saturation".to_owned(),
                state: AgentState::Working,
                chat: true,
            }],
        }],
    };
    let host = Host {
        name: "demo-studio".to_owned(),
        scene: Scene::Custom(Box::new(spec)),
        projects: dir.path().join("projects"),
        chats: Some(chats.clone()),
    };
    let opts = LaunchOptions {
        clock: ClockMode::Manual,
        ..Default::default()
    };
    let socket = dir.path().join("core.sock");
    let server = Server::new_with_options(&host, Journal::default(), &opts).unwrap();
    server.listen(&socket).unwrap();
    let endpoint = Endpoint {
        socket,
        session: "demo".into(),
    };
    let core = Core::connect(&endpoint).unwrap();
    let chat_token = core
        .list(false)
        .unwrap()
        .terminals
        .into_iter()
        .find_map(|terminal| terminal.labels.get(sheprd_chat_protocol::TOKEN).cloned())
        .expect("chat terminal must advertise a chat endpoint token");
    let backend = CoreBackend::new(core, 100);
    let list = backend.terminals().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        sheprd_core_client::agent_kind(&list[0]).map(|k| k.name()),
        Some("codex")
    );
    assert_eq!(
        list[0].title.as_deref(),
        Some("Audit retry budget saturation")
    );
    // App name matching reaches chats too.
    assert_eq!(server.set_agent_state("codex", AgentState::Blocked), 1);
    let updated = backend.terminals().unwrap();
    assert_eq!(updated[0].agent, AgentStatus::Blocked);

    // Answering a blocked chat's permission clears blocked state and resumes the turn.
    use sheprd_chat_protocol::{
        ClientKind, ClientMessage, Command, CommandId, EndpointId, REVISION, ServerMessage,
        VERSION, endpoint_path, read_frame, write_frame,
    };
    let endpoint_id: EndpointId = chat_token.parse().unwrap();
    let chat_sock = endpoint_path(&chats, &endpoint_id);
    let mut stream = std::os::unix::net::UnixStream::connect(&chat_sock).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write_frame(
        &mut stream,
        &ClientMessage::Hello {
            client: ClientKind::Gui,
            revision: REVISION,
            since: None,
            version: VERSION,
            drafts: false,
            auth: false,
            initial_tail: 0,
            lazy_media: false,
            viewed: false,
            reports: false,
            roles: false,
        },
    )
    .unwrap();
    let _welcome: ServerMessage = read_frame(&mut stream).unwrap().unwrap();
    let ServerMessage::Snapshot { transcript, .. } = read_frame(&mut stream).unwrap().unwrap()
    else {
        panic!("expected chat snapshot");
    };
    let permission = transcript
        .permissions
        .first()
        .expect("blocked chat must have a pending permission")
        .id;
    let cmd_id = CommandId::random();
    write_frame(
        &mut stream,
        &ClientMessage::Command {
            id: cmd_id,
            command: Command::Answer {
                permission,
                option: "allow".to_owned(),
            },
        },
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < deadline, "no ack for permission answer");
        if let ServerMessage::Ack { id, rejected } = read_frame(&mut stream).unwrap().unwrap() {
            assert_eq!((id, rejected), (cmd_id, None));
            break;
        }
    }
    server.tick(2);
    let resumed = backend.terminals().unwrap();
    assert_ne!(
        resumed[0].agent,
        AgentStatus::Blocked,
        "blocked chat must resume after permission is granted"
    );

    // Forced chat states must keep the attached transcript and terminal status synchronized.
    let mut transcript = transcript;
    let drain_changes =
        |stream: &mut std::os::unix::net::UnixStream,
         transcript: &mut sheprd_chat_protocol::Transcript,
         until: fn(&sheprd_chat_protocol::Transcript) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !until(transcript) {
                assert!(
                    Instant::now() < deadline,
                    "transcript never reached target state"
                );
                if let ServerMessage::Change { change, .. } = read_frame(stream).unwrap().unwrap() {
                    transcript.apply(&change).unwrap();
                }
            }
        };

    // Setting Done ends the active turn and sets transcript status to Idle.
    assert_eq!(server.set_agent_state("codex", AgentState::Done), 1);
    drain_changes(&mut stream, &mut transcript, |t| {
        t.turn.is_none() && t.status == sheprd_chat_protocol::Status::Idle
    });
    assert_eq!(backend.terminals().unwrap()[0].agent, AgentStatus::Done);

    // Setting Failed updates transcript status to Failed and terminal status to Error.
    assert_eq!(server.set_agent_state("codex", AgentState::Failed), 1);
    drain_changes(&mut stream, &mut transcript, |t| {
        matches!(t.status, sheprd_chat_protocol::Status::Failed { .. })
    });
    let raw_failed = Core::connect(&endpoint).unwrap().list(false).unwrap();
    assert_eq!(
        raw_failed.terminals[0].status.as_ref().map(|s| s.state),
        Some(wire::StatusState::Error)
    );

    // Setting Working starts a turn that transitions cleanly to Done once it finishes.
    assert_eq!(server.set_agent_state("codex", AgentState::Working), 1);
    drain_changes(&mut stream, &mut transcript, |t| {
        t.status == sheprd_chat_protocol::Status::Working
    });
    assert_eq!(backend.terminals().unwrap()[0].agent, AgentStatus::Working);
    for _ in 0..400 {
        server.tick(1);
        if backend.terminals().unwrap()[0].agent == AgentStatus::Done {
            break;
        }
    }
    assert_eq!(
        backend.terminals().unwrap()[0].agent,
        AgentStatus::Done,
        "forced Working chat must transition to Done when its turn ends"
    );
    drain_changes(&mut stream, &mut transcript, |t| {
        t.turn.is_none() && t.status == sheprd_chat_protocol::Status::Idle
    });
}

#[cfg(unix)]
#[test]
fn oversized_missed_recovery_streams_in_chunks_without_stalling() {
    let dir = tempfile::tempdir().unwrap();
    // 10 agents × 32 KiB task text makes the `missed` snapshot > 320 KiB,
    // exceeding the 256 KiB initial stream credit window.
    let big_task = "t".repeat(32 * 1024);
    let agents: Vec<AgentSpec> = (0..10)
        .map(|i| AgentSpec {
            kind: if i % 2 == 0 { "claude" } else { "codex" }.to_owned(),
            task: format!("{i}-{big_task}"),
            state: AgentState::Working,
            chat: false,
        })
        .collect();
    let spec = HostSpec {
        name: "demo-large".to_owned(),
        projects: vec![ProjectSpec {
            name: "acme-api".to_owned(),
            agents,
        }],
    };
    let host = Host {
        name: "demo-large".to_owned(),
        scene: Scene::Custom(Box::new(spec)),
        projects: dir.path().join("projects"),
        chats: None,
    };
    let opts = LaunchOptions {
        clock: ClockMode::Manual,
        ..Default::default()
    };
    let socket = dir.path().join("core.sock");
    let server = Server::new_with_options(&host, Journal::default(), &opts).unwrap();
    server.listen(&socket).unwrap();
    let endpoint = Endpoint {
        socket,
        session: "demo".into(),
    };
    let core = Core::connect(&endpoint).unwrap();
    let mut sub = core.subscribe().unwrap();

    // Emit enough events without reading so stream credit (256 KiB) is exhausted
    // and `missed` recovery is queued.
    for _ in 0..4 {
        server.set_agent_state("all", AgentState::Done);
        server.set_agent_state("all", AgentState::Working);
    }

    // Draining the subscription returns credit incrementally; the >320 KiB `missed`
    // snapshot must stream cleanly in chunks and subsequent events must still arrive.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_missed = false;
    while !saw_missed {
        assert!(
            Instant::now() < deadline,
            "oversized missed recovery stalled without delivering Missed notice"
        );
        for notice in sub.next(Duration::from_millis(200)).unwrap() {
            if let Notice::Missed { terminals, .. } = notice {
                assert_eq!(terminals.len(), 10);
                saw_missed = true;
            }
        }
    }

    // Trigger one more state change after recovery and ensure live events still flow.
    server.set_agent_state("all", AgentState::Idle);
    let mut saw_event = false;
    while !saw_event {
        assert!(
            Instant::now() < deadline,
            "subsequent events stalled after oversized missed recovery"
        );
        for notice in sub.next(Duration::from_millis(200)).unwrap() {
            if matches!(notice, Notice::Event(_)) {
                saw_event = true;
            }
        }
    }
}

#[test]
fn demo_pull_request_keeps_draft_changes_across_reads() {
    let gh = github::DemoGitHub::new("demo-studio", Journal::default(), false);
    let post = |query: &str| {
        let request = serde_json::json!({
            "query": query,
            "variables": {"id": "PR_demo_acme-api_142", "number": 142}
        });
        let github::Reply::Json(200, reply) = gh.handle("POST", "/graphql", Some(&request)) else {
            panic!("expected GraphQL reply");
        };
        reply
    };
    for (action, draft) in [
        ("convertPullRequestToDraft", true),
        ("markPullRequestReadyForReview", false),
    ] {
        let mutation = format!(
            "mutation($id: ID!) {{ {action}(input: {{pullRequestId: $id}}) {{ pullRequest {{ id isDraft headRefOid mergeStateStatus }} }} }}"
        );
        let reply = post(&mutation);
        let pr = &reply["data"][action]["pullRequest"];
        assert_eq!(pr["isDraft"], draft);
        let read = post(
            "query($number: Int!) { repository(owner: \"acme\", name: \"acme-api\") { pullRequest(number: $number) { id isDraft headRefOid mergeStateStatus } } }",
        );
        assert_eq!(pr["mergeStateStatus"], "CLEAN");
        assert!(pr["headRefOid"].is_string());
        for field in ["id", "headRefOid", "mergeStateStatus"] {
            assert_eq!(read["data"]["repository"]["pullRequest"][field], pr[field]);
        }
        assert_eq!(read["data"]["repository"]["pullRequest"]["isDraft"], draft);
    }
}
