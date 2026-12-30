//! Shortcuts that run a command or start a chat instead of prompting.

use super::{super::overlay::open_advertising, *};
use crate::{
    SheprdWindow,
    chat::{brief, shortcuts::run, start::Program as ChatProgram},
    text_shortcuts::approved::Approved,
    window::MockPeer,
};
use gpui::Entity;
use sheprd_chat_protocol::{
    Agent, Choice, ConfigOption, OptionCategory, OptionKind, SETTINGS_ENV, Settings,
};

mod approve;

const REVIEW: &str = "$ sheprd chat new claude --model sonnet --prompt 'Review it'";

/// One shortcut, `run`, which this computer approved.
fn hold(cx: &mut TestAppContext, text: &str) {
    hold_unapproved(cx, text);
    cx.update(|cx| Approved::approve(cx, "run", text));
}

fn hold_unapproved(cx: &mut TestAppContext, text: &str) {
    cx.update(|cx| {
        cx.set_global(Approved::default());
        Store::hold(cx, list(text));
    });
}

/// The host has Claude, whatever this computer has installed.
fn has_claude(view: &mut crate::window::SheprdWindow) {
    let host = view.endpoints[0].id.clone();
    view.chats.agents.record(&host, vec![Agent::Claude]);
}

fn list(text: &str) -> TextShortcuts {
    let shortcut = TextShortcut {
        id: "run".into(),
        title: "Go".into(),
        text: text.into(),
        uses: 0,
        pinned: false,
    };
    TextShortcuts::new([shortcut], 10)
}

/// An idle Claude chat on Opus, on a program that runs commands or not.
fn idle(runs_commands: bool) -> ServerMessage {
    said("Ready.", runs_commands)
}

/// [`idle`], after its agent said `text`.
fn said(text: &str, runs_commands: bool) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.runs_commands = runs_commands;
    transcript.entries = vec![agent(1, text)];
    transcript.options = vec![ConfigOption {
        category: OptionCategory::Model,
        description: None,
        id: "model".into(),
        kind: OptionKind::Select {
            choices: vec![Choice {
                description: None,
                group: None,
                id: "opus".into(),
                name: "Opus".into(),
            }],
            current: "opus".into(),
        },
        name: "Model".into(),
    }];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

/// A window whose host has Claude, whatever this machine has: a real
/// `sheprd-acp` beside the tests would otherwise be asked, and answer for it.
fn open_with_claude(
    cx: &mut TestAppContext,
) -> (Entity<SheprdWindow>, MockPeer, &mut VisualTestContext) {
    let (view, peer, cx) = open_advertising(cx, ConnectTarget::Local, &["tab.create"]);
    view.update(cx, |view, _| {
        let id = view.endpoints[view.selected_endpoint].id.clone();
        view.chats.agents.record(&id, vec![Agent::Claude]);
    });
    (view, peer, cx)
}

fn uses(cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| Store::current(cx).shortcuts[0].uses)
}

#[gpui::test]
fn a_command_shortcut_runs_without_a_prompt_and_keeps_the_draft(cx: &mut TestAppContext) {
    hold(cx, "$ just test");
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(true), cx);
    cx.simulate_input("half a thought");
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcut-terminal-0").is_some());
    click(cx, "chat-shortcut-0");
    poll(&view, &program, cx);
    assert_eq!(
        next_command(&mut stream),
        Command::RunCommand {
            line: "just test".into()
        }
    );
    assert_eq!(draft(&view, cx), "half a thought");
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());
    assert_eq!(uses(cx), 1);
}

#[gpui::test]
fn slash_completion_runs_a_command_and_takes_out_the_query(cx: &mut TestAppContext) {
    hold(cx, "$ just test");
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(true), cx);
    cx.simulate_input("/go");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("enter");
    poll(&view, &program, cx);
    assert_eq!(
        next_command(&mut stream),
        Command::RunCommand {
            line: "just test".into()
        }
    );
    assert_eq!(draft(&view, cx), "");
}

#[gpui::test]
fn a_chat_that_runs_no_commands_sends_the_text(cx: &mut TestAppContext) {
    hold(cx, "$ just test");
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(false), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-shortcut-0");
    poll(&view, &program, cx);
    assert_eq!(next_command(&mut stream), prompt("$ just test"));
}

#[gpui::test]
fn staging_a_command_shortcut_puts_it_in_the_draft_to_edit(cx: &mut TestAppContext) {
    hold(cx, "$ just test");
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(true), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click_with(cx, "chat-shortcut-0", crate::keymap::secondary_key());
    poll(&view, &program, cx);
    assert_eq!(draft(&view, cx), "$ just test\n");
}

#[gpui::test]
fn a_chat_shortcut_starts_its_agent_and_model_and_keeps_the_usual_one(cx: &mut TestAppContext) {
    hold(cx, REVIEW);
    let (view, mut peer, cx) = open_with_claude(cx);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(true), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    // Set once the window's own look for the program has settled.
    view.update(cx, |view, _| {
        has_claude(view);
        view.chats.program = ChatProgram::Found("/opt/herdr-acp".into());
        view.chats.program_briefs = true;
        view.chats.last_started = Some(Agent::Codex);
    });
    click(cx, "chat-shortcut-0");
    // Said at once, before the tab exists.
    assert!(view.read_with(cx, |view, _| view.flash.is_some()));
    cx.run_until_parked();
    let tab = peer.request();
    assert_eq!(tab["method"], "tab.create");
    assert_eq!(tab["params"]["focus"], false);
    let env = &tab["params"]["env"];
    let settings = Settings::decode(env[SETTINGS_ENV].as_str().unwrap()).unwrap();
    assert_eq!(settings.agent, "claude");
    assert_eq!(settings.model.as_deref(), Some("sonnet"));
    let brief = env[brief::FILE_ENV].as_str().unwrap();
    assert!(
        std::fs::read_to_string(brief)
            .unwrap()
            .contains("Review it")
    );
    std::fs::remove_file(brief).unwrap();
    view.read_with(cx, |view, _| {
        assert_eq!(view.chats.last_started, Some(Agent::Codex));
        assert!(view.chats.brief.is_none());
    });
    assert_eq!(uses(cx), 1);
}

#[gpui::test]
fn a_chat_that_cannot_start_says_so(cx: &mut TestAppContext) {
    hold(cx, REVIEW);
    let (view, _peer, cx) = open_with_claude(cx);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(true), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    // Set once the window's own look for the program has settled.
    view.update(cx, |view, _| {
        has_claude(view);
        view.chats.program = ChatProgram::Missing;
        view.chats.last_started = None;
    });
    click(cx, "chat-shortcut-0");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let flash = &view.flash.as_ref().unwrap().0;
        assert!(flash.text.contains("sheprd-acp"), "{}", flash.text);
        assert_eq!(view.chats.last_started, None);
        assert!(!view.chat_starting());
    });
    assert_eq!(uses(cx), 0, "nothing started");
}

#[gpui::test]
fn a_suggested_command_shortcut_is_marked_and_runs_its_command(cx: &mut TestAppContext) {
    hold(cx, "$ just test");
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let offered = said("Done.\n::next shortcut:run", true);
    let mut stream = attach_with(&view, &program, offered, cx);
    poll(&view, &program, cx);
    let chip = cx.debug_bounds("chat-next-0").unwrap();
    let icon = cx.debug_bounds("chat-next-runs-0").expect("the run icon");
    assert!(chip.contains(&icon.center()));
    click(cx, "chat-next-0");
    assert_eq!(
        next_command(&mut stream),
        Command::RunCommand {
            line: "just test".into()
        }
    );
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-next-steps").is_none());
    assert_eq!(uses(cx), 1);
}

#[gpui::test]
fn a_suggested_chat_that_cannot_start_is_offered_again(cx: &mut TestAppContext) {
    // One fails as it is picked, one once its prompt is written.
    for text in ["$ sheprd chat new claude", REVIEW] {
        hold(cx, text);
        let (view, _peer, cx) = open_with_claude(cx);
        let program = Program::new();
        let offered = said("Done.\n::next shortcut:run", true);
        let _stream = attach_with(&view, &program, offered, cx);
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-next-runs-0").is_some());
        // Set once the window's own look for the program has settled.
        cx.run_until_parked();
        view.update(cx, |view, _| view.chats.program = ChatProgram::Missing);
        click(cx, "chat-next-0");
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            assert_eq!(view.chats.program, ChatProgram::Missing, "{text}");
            assert!(!view.chat_starting(), "{text}");
        });
        poll(&view, &program, cx);
        assert!(cx.debug_bounds("chat-next-0").is_some(), "{text}");
        assert_eq!(uses(cx), 0, "{text}");
    }
}

#[test]
fn a_command_is_shown_as_it_runs_and_a_long_prompt_cut() {
    let mut transcript = Transcript::new("Claude");
    let shown = |text: &str, transcript: &Transcript| run::command(text, transcript);
    assert_eq!(shown("$ just test", &transcript), None);
    transcript.runs_commands = true;
    assert_eq!(shown("$ just test", &transcript).unwrap(), "just test");
    assert_eq!(shown("Go on", &transcript), None);
    let long = format!("$ sheprd chat new --prompt '{}'", "é ".repeat(200));
    let cut = shown(&long, &transcript).unwrap();
    assert!(cut.starts_with("sheprd chat new --prompt 'é"));
    assert!(cut.ends_with('…') && cut.chars().count() == 121);
}

#[gpui::test]
fn a_chat_does_not_start_elsewhere_once_its_pane_closed(cx: &mut TestAppContext) {
    hold(cx, REVIEW);
    let (view, _peer, cx) = open_with_claude(cx);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(true), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.chats.program = ChatProgram::Found("/opt/herdr-acp".into());
            view.chats.program_briefs = true;
            view.pick_running_shortcut("w1:p1", "run", "Go", REVIEW, window, cx);
            // Closed while its prompt is written, with a workspace in front.
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.panes.retain(|pane| pane.pane_id != "w1:p1");
            assert!(snapshot.focused_workspace_id.is_some());
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.chat_starting());
        let flash = &view.flash.as_ref().unwrap().0;
        assert!(flash.text.contains("has closed"), "{}", flash.text);
    });
    assert_eq!(uses(cx), 0);
}
