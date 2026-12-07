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
        hosts: None,
        agents: None,
        tps: Some(20),
        clock: ClockMode::Manual,
        bare: true,
    };
    let (scenes, failing) = Preset::resolve(&opts).unwrap();
    assert!(failing);
    assert_eq!(scenes.len(), 1);

    let host = Host {
        name: scenes[0].host().to_owned(),
        scene: scenes[0].clone(),
        projects: dir.path().join(scenes[0].host()),
        chats: None,
    };
    let server = Server::new_with_options(&host, Journal::default(), &opts).unwrap();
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
    let (s1, _) = Preset::resolve(&scaled).unwrap();
    let (s2, _) = Preset::resolve(&scaled).unwrap();
    assert_eq!(s1, s2, "same seed must produce identical scenarios");
    assert_eq!(s1.len(), 3);
}
