//! A chat that may still switch agents offers them in the composer, and
//! stops offering them once its first prompt reached the agent.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Agent, Command, Harnesses, Rejection};
use sheprd_client::ConnectTarget;

fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

fn choosing(epoch: u128, agent: Agent, available: &[Agent]) -> ServerMessage {
    let mut transcript = Transcript::new(agent.display_name());
    transcript.status = Status::Idle;
    transcript.harnesses = Some(Harnesses {
        available: available.to_vec(),
        current: Some(agent),
    });
    ServerMessage::Snapshot {
        cursor: cursor(epoch, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn the_picker_switches_the_agent_and_goes_with_the_first_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let both = [Agent::Claude, Agent::Codex];
    let mut stream = attach_with(&view, &program, choosing(1, Agent::Claude, &both), cx);
    let picker = cx.debug_bounds("chat-agent-picker").unwrap();
    cx.simulate_click(picker.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-menu-row-0").is_some());
    let codex = cx.debug_bounds("chat-menu-row-1").unwrap();
    cx.simulate_click(codex.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-menu").is_none());
    assert_eq!(
        next_command(&mut stream),
        Command::SwitchAgent {
            agent: Agent::Codex,
            model: None,
            when_idle: true,
        }
    );
    // The next chat the launcher starts uses the agent picked here.
    let last = view.read_with(cx, |view, _| view.chats.last_started);
    assert_eq!(last, Some(Agent::Codex));

    // The program starts over with the new agent, still offering both.
    send(&mut stream, &choosing(2, Agent::Codex, &both));
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats
                .panes()
                .any(|pane| pane.session.transcript().agent == "Codex")
        })
    });
    assert!(cx.debug_bounds("chat-agent-picker").is_some());

    // The first prompt closes the choice.
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::Harnesses { harnesses: None },
            cursor: cursor(2, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-agent-picker").is_none()
    });
}

#[gpui::test]
fn picking_the_running_agent_sends_nothing(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let both = [Agent::Claude, Agent::Codex];
    let mut stream = attach_with(&view, &program, choosing(1, Agent::Claude, &both), cx);
    let picker = cx.debug_bounds("chat-agent-picker").unwrap();
    cx.simulate_click(picker.center(), Modifiers::default());
    poll(&view, &program, cx);
    let claude = cx.debug_bounds("chat-menu-row-0").unwrap();
    cx.simulate_click(claude.center(), Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_input("hello");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        Command::Prompt {
            origin: Some(TYPED_HERE),
            text: "hello".into(),
            attachments: Vec::new(),
        }
    );
}

#[gpui::test]
fn a_lone_agent_offers_no_picker(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let lone = choosing(1, Agent::Claude, &[Agent::Claude]);
    let _stream = attach_with(&view, &program, lone, cx);
    assert!(cx.debug_bounds("chat-agent-picker").is_none());
}

#[gpui::test]
fn a_fixed_chat_offers_no_picker(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let fixed = snapshot(cursor(1, 0), Vec::new());
    let _stream = attach_with(&view, &program, fixed, cx);
    assert!(cx.debug_bounds("chat-agent-picker").is_none());
}

#[gpui::test]
fn typing_in_the_composer_closes_the_picker(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let both = [Agent::Claude, Agent::Codex];
    let _stream = attach_with(&view, &program, choosing(1, Agent::Claude, &both), cx);
    let picker = cx.debug_bounds("chat-agent-picker").unwrap();
    cx.simulate_click(picker.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-menu").is_some());
    cx.simulate_input("h");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-menu").is_none());
    let typed = view.read_with(cx, |view, cx| {
        view.chats
            .panes()
            .find_map(|pane| pane.composer.as_ref())
            .map(|input| input.read(cx).text().to_owned())
    });
    assert_eq!(typed.as_deref(), Some("h"));
}

#[gpui::test]
fn agents_left_out_of_the_list_are_not_offered(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        view.config.chat.agents = crate::config::ChatAgents::only(&[Agent::Pi]);
    });
    let program = Program::new();
    let installed = [Agent::Claude, Agent::Codex, Agent::Pi];
    let _stream = attach_with(&view, &program, choosing(1, Agent::Pi, &installed), cx);
    assert!(cx.debug_bounds("chat-agent-picker").is_none());
}

#[gpui::test]
fn remote_chats_offer_their_hosts_agents_ignoring_local_filter(cx: &mut TestAppContext) {
    let target = ConnectTarget::Ssh {
        target: "remote".into(),
        session: "default".into(),
    };
    let (view, _peer, cx) = open(cx, target);
    view.update(cx, |view, _| {
        view.config.chat.agents = crate::config::ChatAgents::only(&[Agent::Pi]);
        let id = view.endpoints[0].id.clone();
        view.chats
            .agents
            .record(&id, vec![Agent::Claude, Agent::Codex]);
    });
    let program = Program::new();
    let remote_agents = [Agent::Claude, Agent::Codex];
    let mut stream = attach_with(
        &view,
        &program,
        choosing(1, Agent::Claude, &remote_agents),
        cx,
    );
    let picker = cx.debug_bounds("chat-agent-picker").unwrap();
    cx.simulate_click(picker.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-menu-row-0").is_some());
    let codex = cx.debug_bounds("chat-menu-row-1").unwrap();
    cx.simulate_click(codex.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(
        next_command(&mut stream),
        Command::SwitchAgent {
            agent: Agent::Codex,
            model: None,
            when_idle: true,
        }
    );

    // Setting a per-host filter for this remote host narrows its picker too.
    view.update(cx, |view, _| {
        view.config.chat.host_agents.insert(
            "ssh:remote".into(),
            crate::config::ChatAgents::only(&[Agent::Claude]),
        );
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-agent-picker").is_none());
}

/// Picking another agent while a turn runs switches once it ends: the button
/// shows the agent picked, for the next prompt, until the chat runs it.
#[gpui::test]
fn picking_while_working_switches_for_the_next_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let both = [Agent::Claude, Agent::Codex];
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = choosing(1, Agent::Claude, &both)
    else {
        unreachable!()
    };
    transcript.status = Status::Working;
    transcript.turn = Some(sheprd_chat_protocol::Turn {
        started_ms: 7,
        automated: false,
        answered: false,
    });
    let working = ServerMessage::Snapshot { cursor, transcript };
    let mut stream = attach_with(&view, &program, working, cx);
    assert!(cx.debug_bounds("chat-agent-next-prompt").is_none());
    let picker = cx.debug_bounds("chat-agent-picker").unwrap();
    cx.simulate_click(picker.center(), Modifiers::default());
    poll(&view, &program, cx);
    let codex = cx.debug_bounds("chat-menu-row-1").unwrap();
    cx.simulate_click(codex.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(
        next_command(&mut stream),
        Command::SwitchAgent {
            agent: Agent::Codex,
            model: None,
            when_idle: true,
        }
    );
    assert!(cx.debug_bounds("chat-agent-next-prompt").is_some());

    // Once the turn ends the program starts Codex, and the caption goes.
    send(&mut stream, &choosing(2, Agent::Codex, &both));
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-agent-next-prompt").is_none()
    });
}

/// A pick already shown is sent again, since another client may have
/// changed the scheduled switch, and a refused one drops its caption.
#[gpui::test]
fn picking_again_resends_and_a_refusal_drops_the_caption(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let both = [Agent::Claude, Agent::Codex];
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = choosing(1, Agent::Claude, &both)
    else {
        unreachable!()
    };
    transcript.status = Status::Working;
    transcript.turn = Some(sheprd_chat_protocol::Turn {
        started_ms: 7,
        automated: false,
        answered: false,
    });
    let working = ServerMessage::Snapshot { cursor, transcript };
    let mut stream = attach_with(&view, &program, working, cx);
    let pick_codex = |cx: &mut gpui::VisualTestContext| {
        let picker = cx.debug_bounds("chat-agent-picker").unwrap();
        cx.simulate_click(picker.center(), Modifiers::default());
        poll(&view, &program, cx);
        let codex = cx.debug_bounds("chat-menu-row-1").unwrap();
        cx.simulate_click(codex.center(), Modifiers::default());
        poll(&view, &program, cx);
    };
    let switch = Command::SwitchAgent {
        agent: Agent::Codex,
        model: None,
        when_idle: true,
    };
    pick_codex(cx);
    assert_eq!(next_command(&mut stream), switch);
    assert!(cx.debug_bounds("chat-agent-next-prompt").is_some());

    // Codex shows already, yet picking it again sends it again.
    pick_codex(cx);
    let id = match read(&mut stream) {
        Some(ClientMessage::Command { command, id }) => {
            assert_eq!(command, switch);
            id
        }
        other => panic!("a command, got {other:?}"),
    };
    send(
        &mut stream,
        &ServerMessage::Ack {
            id,
            rejected: Some(Rejection::AgentMissing),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-agent-next-prompt").is_none()
    });
}
