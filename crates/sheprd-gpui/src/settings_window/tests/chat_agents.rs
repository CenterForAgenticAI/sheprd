//! Settings > Chat > Agents: a switch per agent narrows which installed
//! agents chats offer, and the last one on stays on.
use super::*;
use crate::config::{ChatAgents, PiProgram, preferences::Preference};
use crate::settings_window::inputs::DropdownField;
use gpui::{px, size};
use sheprd_chat_protocol::Agent;
use std::sync::{Arc, Mutex};

#[gpui::test]
fn lumen_follows_labs_without_hiding_text_shortcuts(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(1050.), px(5200.)));
    for lumen in [false, true, false] {
        view.update(cx, |view, cx| {
            view.section = Section::Chat;
            view.config.features.lumen = lumen;
            cx.notify();
        });
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        assert_eq!(cx.debug_bounds("chat-agents-lumen").is_some(), lumen);
        assert!(cx.debug_bounds("chat-drill-text-shortcuts").is_some());
    }
}

#[gpui::test]
fn each_agent_switch_saves_the_narrowed_list_and_the_last_stays_on(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = Arc::new(Mutex::new(Vec::new()));
    view.update(cx, |view, _| {
        let captured = edits.clone();
        view.controls.preference_io = Some(controls::preferences::PreferenceIo::recording(
            move |edit| captured.lock().unwrap().push(edit),
        ));
        view.config.features.acp_chats = true;
        view.config.features.lumen = true;
        view.section = Section::Chat;
    });
    cx.simulate_resize(size(px(960.), px(4000.)));
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        let point = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector}"))
            .center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
    };
    click(cx, "chat-agents-codex-toggle");
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatAgents(
            ChatAgents::All.toggled(Agent::Codex)
        ))
    );

    // With only Pi left, its switch does nothing.
    let count = edits.lock().unwrap().len();
    view.update(cx, |view, cx| {
        view.config.chat.agents = ChatAgents::only(&[Agent::Pi]);
        cx.notify();
    });
    click(cx, "chat-agents-pi-toggle");
    assert_eq!(edits.lock().unwrap().len(), count);
    click(cx, "chat-agents-claude-toggle");
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatAgents(ChatAgents::only(&[
            Agent::Claude,
            Agent::Pi
        ])))
    );
}

#[gpui::test]
fn multi_host_settings_shows_probed_agents_models_and_saves_per_host(cx: &mut TestAppContext) {
    use crate::endpoint::Endpoint;
    use sheprd_chat_protocol::{
        AgentInfo, Choice, ConfigOption, HostAgents, Mode, Modes, OptionCategory, OptionKind,
        OptionValue, Setting, Settings,
    };
    use sheprd_client::ConnectTarget;

    let claude_info = AgentInfo {
        agent: Agent::Claude,
        modes: Some(Modes {
            available: vec![
                Mode {
                    description: None,
                    id: "default".into(),
                    name: "Default".into(),
                },
                Mode {
                    description: None,
                    id: "plan".into(),
                    name: "Plan".into(),
                },
            ],
            current: "default".into(),
        }),
        options: vec![
            ConfigOption {
                category: OptionCategory::Model,
                description: None,
                id: "model".into(),
                kind: OptionKind::Select {
                    choices: vec![
                        Choice {
                            description: None,
                            group: None,
                            id: "sonnet".into(),
                            name: "Claude Sonnet".into(),
                        },
                        Choice {
                            description: None,
                            group: None,
                            id: "opus".into(),
                            name: "Claude Opus".into(),
                        },
                    ],
                    current: "sonnet".into(),
                },
                name: "Model".into(),
            },
            ConfigOption {
                category: OptionCategory::ThoughtLevel,
                description: None,
                id: "thought_level".into(),
                kind: OptionKind::Select {
                    choices: vec![Choice {
                        description: None,
                        group: None,
                        id: "high".into(),
                        name: "High".into(),
                    }],
                    current: "high".into(),
                },
                name: "Thinking".into(),
            },
        ],
        picked: Some(Settings {
            model: None,
            agent: "claude".into(),
            mode: None,
            options: vec![Setting {
                id: "model".into(),
                value: OptionValue::Choice { id: "opus".into() },
            }],
            auto_accept: false,
        }),
    };

    let summary = pages::chat::agent_summary(&claude_info);
    assert!(summary.contains("Claude Opus"), "{summary}");
    assert!(summary.contains("Claude Sonnet"), "{summary}");
    assert!(summary.contains("High"), "{summary}");
    assert!(summary.contains("Default, Plan"), "{summary}");

    let edits = Arc::new(Mutex::new(Vec::new()));
    let captured = edits.clone();
    let (source_holder, view, cx) = {
        let mut kept: Option<Entity<SheprdWindow>> = None;
        let (view, cx) = cx.add_window_view(|window, cx| {
            let source = cx.new(|cx| {
                let mut main = crate::sidebar::layout_tests::fixture_window(window, cx);
                main.endpoints[0].connection.target = ConnectTarget::Local;
                let local_id = main.endpoints[0].id.clone();
                main.endpoints.push(Endpoint::new(
                    "remote-dev".into(),
                    "Dev Box".into(),
                    ConnectTarget::Ssh {
                        target: "dev-box".into(),
                        session: "default".into(),
                    },
                    true,
                ));
                main.chats.agents.record_inventory(
                    &local_id,
                    HostAgents {
                        agents: vec![claude_info.clone(), AgentInfo::bare(Agent::Pi)],
                    },
                );
                main.chats.agents.record_inventory(
                    "remote-dev",
                    HostAgents {
                        agents: vec![
                            AgentInfo::bare(Agent::Claude),
                            AgentInfo::bare(Agent::Codex),
                        ],
                    },
                );
                main
            });
            kept = Some(source.clone());
            let mut settings = SettingsWindow::new(source.downgrade(), cx);
            settings.controls.preference_io = Some(controls::preferences::PreferenceIo::recording(
                move |edit| captured.lock().unwrap().push(edit),
            ));
            settings.config.features.acp_chats = true;
            settings.section = Section::Chat;
            settings
        });
        (kept.unwrap(), view, cx)
    };
    let _keep_alive = source_holder;
    cx.simulate_resize(size(px(960.), px(4000.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    };
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        draw(cx);
        let point = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector}"))
            .center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
    };

    // Local host is selected initially: host switcher shows, and only locally
    // installed agents (Claude, Pi) appear — Codex is omitted.
    draw(cx);
    assert!(cx.debug_bounds("chat-agents-host-control-0").is_some());
    assert!(cx.debug_bounds("chat-agents-host-control-1").is_some());
    assert!(cx.debug_bounds("chat-agents-claude-description").is_some());
    assert!(cx.debug_bounds("chat-agents-pi").is_some());
    // The Pi program picker follows the Pi agent's row inside the card.
    assert!(cx.debug_bounds("chat-pi-program").is_some());
    assert!(cx.debug_bounds("chat-agents-codex").is_none());

    // Switch to the remote Dev Box host in Settings > Chat > Agents.
    click(cx, "chat-agents-host-control-1");
    draw(cx);
    assert!(cx.debug_bounds("chat-agents-claude").is_some());
    assert!(cx.debug_bounds("chat-agents-codex").is_some());
    assert!(cx.debug_bounds("chat-agents-pi").is_none());
    // Dev Box has no Pi installed, so the picker has no row to follow.
    assert!(cx.debug_bounds("chat-pi-program").is_none());

    // Turning off Codex on Dev Box writes a per-host preference without
    // modifying Local's [chat] agents.
    click(cx, "chat-agents-codex-toggle");
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatHostAgents {
            host: "ssh:dev-box".into(),
            agents: ChatAgents::only(&[Agent::Claude]),
        })
    );

    // With only Claude enabled on Dev Box, turning off the last installed
    // agent on that host is disabled.
    let count = edits.lock().unwrap().len();
    view.update(cx, |view, cx| {
        view.config
            .chat
            .host_agents
            .insert("ssh:dev-box".into(), ChatAgents::only(&[Agent::Claude]));
        cx.notify();
    });
    click(cx, "chat-agents-claude-toggle");
    assert_eq!(edits.lock().unwrap().len(), count);
}

/// The Pi program picker sits directly under the Pi agent's switch inside
/// the Agents card: while Pi is on it opens and saves through the shared
/// dropdown wiring, and while Pi is off it dims with its reason and stops
/// responding to clicks.
#[gpui::test]
fn the_pi_program_picker_follows_the_pi_agent_switch(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{AgentInfo, HostAgents};
    use sheprd_client::ConnectTarget;

    let edits = Arc::new(Mutex::new(Vec::new()));
    let captured = edits.clone();
    let (source_holder, view, cx) = {
        let mut kept: Option<Entity<SheprdWindow>> = None;
        let (view, cx) = cx.add_window_view(|window, cx| {
            let source = cx.new(|cx| {
                let mut main = crate::sidebar::layout_tests::fixture_window(window, cx);
                main.endpoints[0].connection.target = ConnectTarget::Local;
                let local_id = main.endpoints[0].id.clone();
                main.chats.agents.record_inventory(
                    &local_id,
                    HostAgents {
                        agents: vec![AgentInfo::bare(Agent::Pi), AgentInfo::bare(Agent::Claude)],
                    },
                );
                main
            });
            kept = Some(source.clone());
            let mut settings = SettingsWindow::new(source.downgrade(), cx);
            settings.controls.preference_io = Some(controls::preferences::PreferenceIo::recording(
                move |edit| captured.lock().unwrap().push(edit),
            ));
            settings.config.features.acp_chats = true;
            settings.section = Section::Chat;
            settings
        });
        (kept.unwrap(), view, cx)
    };
    let _keep_alive = source_holder;
    cx.simulate_resize(size(px(960.), px(2400.)));
    cx.update(|window, _| window.activate_window());
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    };
    draw(cx);

    // The picker renders directly under the Pi agent's row, inside the card.
    let pi = cx.debug_bounds("chat-agents-pi").unwrap();
    let picker = cx.debug_bounds("chat-pi-program").unwrap();
    let claude = cx.debug_bounds("chat-agents-claude").unwrap();
    assert!(pi.top() < picker.top(), "{pi:?} {picker:?}");
    assert!(picker.top() < claude.top(), "{picker:?} {claude:?}");

    // While Pi is on, the picker opens and a pick saves the choice.
    let control = cx.debug_bounds("chat-pi-program-control").unwrap().center();
    cx.simulate_click(control, Default::default());
    cx.run_until_parked();
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.dropdown.is_some()));
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.dropdown.is_none()));
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatPiProgram(PiProgram::PiBolt))
    );

    // A pick re-checks the row's gate: a list left open while Pi turns off
    // in the meantime saves nothing, hidden list or not.
    let control = cx.debug_bounds("chat-pi-program-control").unwrap().center();
    cx.simulate_click(control, Default::default());
    cx.run_until_parked();
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.dropdown.is_some()));
    view.update(cx, |view, cx| {
        view.config.chat.agents = ChatAgents::only(&[Agent::Claude]);
        cx.notify();
    });
    draw(cx);
    view.update(cx, |view, cx| {
        view.pick_dropdown(DropdownField::PiProgram, 2, cx)
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.dropdown.is_none()));
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::ChatPiProgram(PiProgram::PiBolt))
    );

    // Turning Pi off keeps the row but dims it with its reason, and the
    // picker no longer responds to clicks.
    view.update(cx, |view, cx| {
        view.config.chat.agents = ChatAgents::only(&[Agent::Claude]);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-pi-program-reason").is_some());
    let control = cx.debug_bounds("chat-pi-program-control").unwrap().center();
    cx.simulate_click(control, Default::default());
    cx.run_until_parked();
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.dropdown.is_none()));
}

#[gpui::test]
fn settings_redraws_when_main_window_switches_hosts_with_cached_inventories(
    cx: &mut TestAppContext,
) {
    use crate::endpoint::Endpoint;
    use sheprd_chat_protocol::{AgentInfo, HostAgents};
    use sheprd_client::ConnectTarget;
    use std::sync::atomic::AtomicBool;

    let (source, view, cx) = {
        let mut kept: Option<Entity<SheprdWindow>> = None;
        let (view, cx) = cx.add_window_view(|window, cx| {
            let source = cx.new(|cx| {
                let mut main = crate::sidebar::layout_tests::fixture_window(window, cx);
                main.endpoints[0].connection.target = ConnectTarget::Local;
                let local_id = main.endpoints[0].id.clone();
                main.endpoints.push(Endpoint::new(
                    "remote-dev".into(),
                    "Dev Box".into(),
                    ConnectTarget::Ssh {
                        target: "dev-box".into(),
                        session: "default".into(),
                    },
                    true,
                ));
                main.chats.agents.record_inventory(
                    &local_id,
                    HostAgents {
                        agents: vec![AgentInfo::bare(Agent::Pi)],
                    },
                );
                main.chats.agents.record_inventory(
                    "remote-dev",
                    HostAgents {
                        agents: vec![AgentInfo::bare(Agent::Codex)],
                    },
                );
                main
            });
            kept = Some(source.clone());
            let mut settings = SettingsWindow::new(source.downgrade(), cx);
            settings.config.features.acp_chats = true;
            settings.section = Section::Chat;
            settings.sync_chat_agents(&source, cx);
            settings
        });
        (kept.unwrap(), view, cx)
    };
    cx.simulate_resize(size(px(960.), px(4000.)));
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    };

    // Initially follows Local (Pi).
    draw(cx);
    assert!(cx.debug_bounds("chat-agents-pi").is_some());
    assert!(cx.debug_bounds("chat-agents-codex").is_none());

    // Switch the main window to Dev Box without bumping probe revision;
    // sync_chat_agents must still detect the host switch and redraw Settings.
    let notified = Arc::new(AtomicBool::new(false));
    let observed = notified.clone();
    let _sub = cx.update(|_, cx| {
        cx.observe(&view, move |_, _| {
            observed.store(true, Ordering::SeqCst);
        })
    });
    source.update(cx, |main, cx| {
        main.selected_endpoint = 1;
        cx.notify();
    });
    view.update(cx, |settings, cx| {
        settings.sync_chat_agents(&source, cx);
    });
    assert!(
        notified.load(Ordering::SeqCst),
        "Settings must redraw when the main window switches hosts even with unchanged probe revision"
    );
    draw(cx);
    assert!(cx.debug_bounds("chat-agents-codex").is_some());
    assert!(cx.debug_bounds("chat-agents-pi").is_none());
}
