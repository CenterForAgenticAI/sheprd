//! The rail lists what runs beside the conversation in its own sections,
//! stands in for the working row's table, and stops what can be stopped.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState, Command};
use sheprd_client::ConnectTarget;

fn activity(call: &str, kind: ActivityKind, stoppable: bool) -> Activity {
    Activity {
        call_id: call.into(),
        detail: Some("Compiling".into()),
        finished_ms: None,
        kind,
        label: "npm run dev".into(),
        started_ms: now_ms().saturating_sub(65_000),
        state: ActivityState::Running,
        stoppable,
    }
}

fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

fn snapshot(activities: Vec<Activity>, read_only: bool) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "It runs in the background.")];
    transcript.activities = activities;
    transcript.read_only = read_only;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn each_kind_of_work_gets_its_section_and_the_row_opens_no_table(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![
        activity("agent", ActivityKind::Subagent, false),
        activity("shell", ActivityKind::Shell, false),
        activity("watch", ActivityKind::Monitor, false),
        activity("workflow", ActivityKind::Other, false),
    ];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_some());
    for section in [
        "chat-rail-section-0",
        "chat-rail-section-1",
        "chat-rail-section-2",
        "chat-rail-section-6",
    ] {
        assert!(cx.debug_bounds(section).is_some(), "{section}");
    }
    let row = cx.debug_bounds("chat-running").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-running-table").is_none());
}

#[gpui::test]
fn stop_asks_at_once_for_the_work_it_is_on(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, true)];
    let mut stream = attach_with(&view, &program, snapshot(work, false), cx);
    let stop = cx.debug_bounds("chat-rail-stop-shell").unwrap();
    cx.simulate_click(stop.center(), Modifiers::default());
    assert_eq!(
        next_command(&mut stream),
        Command::StopActivity {
            call_id: "shell".into()
        }
    );
}

#[gpui::test]
fn work_the_agent_cannot_stop_offers_no_stop(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail-section-1").is_some());
    assert!(cx.debug_bounds("chat-rail-stop-shell").is_none());
}

#[gpui::test]
fn a_read_only_chat_offers_no_stop(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, true)];
    let _stream = attach_with(&view, &program, snapshot(work, true), cx);
    assert!(cx.debug_bounds("chat-rail-section-1").is_some());
    assert!(cx.debug_bounds("chat-rail-stop-shell").is_none());
}

#[gpui::test]
fn classic_rail_mode_keeps_the_native_rust_rail(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.config.chat.rail = crate::config::ChatRailMode::Classic;
    });
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, true)];
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(work, false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.plan = vec![
        sheprd_chat_protocol::PlanEntry {
            content: "Audit rail".into(),
            priority: Default::default(),
            status: sheprd_chat_protocol::PlanStatus::Completed,
        },
        sheprd_chat_protocol::PlanEntry {
            content: "Polish badges".into(),
            priority: Default::default(),
            status: sheprd_chat_protocol::PlanStatus::InProgress,
        },
    ];
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(cx.debug_bounds("chat-plan-progress").is_some());
    assert!(cx.debug_bounds("chat-rail-section-1").is_some());
    let stop = cx.debug_bounds("chat-rail-stop-shell").unwrap();
    cx.simulate_click(stop.center(), Modifiers::default());
    assert_eq!(
        next_command(&mut stream),
        Command::StopActivity {
            call_id: "shell".into()
        }
    );
}

#[gpui::test]
fn a_custom_luau_chat_rail_mod_replaces_the_rail(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().join("custom-rail");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(
        custom.join("mod.toml"),
        "name = \"custom-rail\"\napi = 1\nplaces = [\"chat_rail\"]\n",
    )
    .unwrap();
    std::fs::write(
        custom.join("main.luau"),
        "local ui = require(\"@herdr/ui\")\n\
         return herdr.mod {\n\
           watch = { \"chat\" },\n\
           view = function(_, app)\n\
             if not app.chat then return nil end\n\
             return ui.row { id = \"custom-rail-marker\", ui.text(\"custom\") }\n\
           end,\n\
         }\n",
    )
    .unwrap();

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.mods = crate::mods::Mods::in_dir(dir.path().to_path_buf());
        window.config.chat.rail = crate::config::ChatRailMode::Mod("custom-rail".into());
    });
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(cx.debug_bounds("custom-rail-marker").is_some());

    // Disabling that custom mod stops its worker and falls back to classic.
    view.update(cx, |window, _| {
        window.config.mods.disabled.push("custom-rail".into());
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("custom-rail-marker").is_none());
    assert!(cx.debug_bounds("chat-rail").is_some());
}

#[gpui::test]
fn a_custom_rail_returning_nil_keeps_the_running_table_accessible(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().join("quiet-rail");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(
        custom.join("mod.toml"),
        "name = \"quiet-rail\"\napi = 1\nplaces = [\"chat_rail\"]\n",
    )
    .unwrap();
    std::fs::write(
        custom.join("main.luau"),
        "return herdr.mod { watch = { \"chat\" }, view = function() return nil end }\n",
    )
    .unwrap();

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.mods = crate::mods::Mods::in_dir(dir.path().to_path_buf());
        window.config.chat.rail = crate::config::ChatRailMode::Mod("quiet-rail".into());
    });
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_none());
    let row = cx.debug_bounds("chat-running").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(
        cx.debug_bounds("chat-running-table").is_some(),
        "when a custom rail hides itself, the running-work fallback table stays accessible"
    );
}

#[gpui::test]
fn huge_agent_plans_are_capped_in_chat_mod_state(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(Vec::new(), false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.plan = (0..1_200)
        .map(|i| sheprd_chat_protocol::PlanEntry {
            content: format!("step {i}"),
            priority: Default::default(),
            status: sheprd_chat_protocol::PlanStatus::Pending,
        })
        .collect();
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    cx.update(|_, cx| {
        view.read_with(cx, |window, cx| {
            let chat = window.chats.pane("w1:p1").unwrap();
            let state = window.chat_mod_state(chat, now_ms(), cx);
            assert_eq!(state.plan.len(), crate::mods::MAX_CHAT_ITEMS);
        });
    });
}

#[gpui::test]
fn both_luau_and_classic_rails_order_pr_plan_work_changed(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{
        PlanEntry, PlanStatus, PullRequest, PullRequestAction, Tool, ToolContent, ToolKind,
        ToolStatus,
    };

    for mode in [
        crate::config::ChatRailMode::Luau,
        crate::config::ChatRailMode::Classic,
    ] {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        view.update(cx, |window, _| {
            window.config.chat.rail = mode.clone();
        });
        let program = Program::new();
        let edit = Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(Tool {
                call_id: "edit-1".into(),
                content: vec![ToolContent::Diff {
                    path: "/work/src/lib.rs".into(),
                    old: Some("a\n".into()),
                    new: "b\n".into(),
                }],
                kind: ToolKind::Edit,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Edit".into(),
            }),
        };
        let work = vec![activity("shell", ActivityKind::Shell, false)];
        let ServerMessage::Snapshot {
            cursor,
            mut transcript,
        } = snapshot(work, false)
        else {
            unreachable!("snapshot returns a Snapshot");
        };
        transcript.entries.push(edit);
        transcript.plan = vec![PlanEntry {
            content: "Ship unified order".into(),
            priority: Default::default(),
            status: PlanStatus::InProgress,
        }];
        let mut pull =
            PullRequest::parse("https://github.com/sheprd-labs/sheprd/pull/1955").unwrap();
        pull.actions = vec![PullRequestAction::Created];
        transcript.pull_requests = vec![pull];
        let _stream = attach_with(
            &view,
            &program,
            ServerMessage::Snapshot { cursor, transcript },
            cx,
        );

        let pr = cx.debug_bounds("chat-rail-section-5").unwrap();
        let plan = cx.debug_bounds("chat-rail-section-3").unwrap();
        let shells = cx.debug_bounds("chat-rail-section-1").unwrap();
        let changed = cx.debug_bounds("chat-rail-section-4").unwrap();
        assert!(pr.top() < plan.top(), "{mode:?}: PR above Plan");
        assert!(plan.top() < shells.top(), "{mode:?}: Plan above Work");
        assert!(shells.top() < changed.top(), "{mode:?}: Work above Changed");
    }
}
