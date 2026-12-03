use super::*;
use gpui::{Modifiers, ScrollDelta, ScrollEvent, point, px};
use sheprd_chat_protocol::{
    Agent, Choice, ClientMessage, Command, ConfigOption, Harnesses, OptionCategory, OptionKind,
    Usage,
};

/// Even in a narrow pane with long setting labels, the footer buttons stay on
/// one line while context use and send stay anchored at the end.
#[gpui::test]
fn footer_buttons_stay_on_one_line_in_narrow_panes(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Working;
    transcript.entries = vec![agent(1, "Looking.")];
    transcript.usage = Some(Usage {
        used: 253_500,
        size: 1_000_000,
        cost: None,
    });
    transcript.options = [
        (
            "model",
            OptionCategory::Model,
            "Opus 5.5 (recommended) with a long model name",
        ),
        ("effort", OptionCategory::ThoughtLevel, "Auto"),
        ("mode", OptionCategory::Mode, "Bypass Permissions"),
    ]
    .into_iter()
    .map(|(id, category, name)| ConfigOption {
        id: id.into(),
        category,
        name: id.into(),
        description: None,
        kind: OptionKind::Select {
            choices: vec![Choice {
                id: "selected".into(),
                name: name.into(),
                description: None,
                group: None,
            }],
            current: "selected".into(),
        },
    })
    .collect();
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    for mode in [
        ChatLayoutMode::Timeline,
        ChatLayoutMode::Document,
        ChatLayoutMode::Cards,
        ChatLayoutMode::IA,
        ChatLayoutMode::Bubbles,
        ChatLayoutMode::IMessage,
    ] {
        switch(&view, mode, cx);
        view.update(cx, |view, cx| {
            view.config.chat.max_width = 420;
            cx.notify();
        });
        poll(&view, &program, cx);
        let footer = cx.debug_bounds("chat-settings").unwrap();
        let options = cx.debug_bounds("chat-settings-options").unwrap();
        let model = cx.debug_bounds("chat-setting-model").unwrap();
        let effort = cx.debug_bounds("chat-setting-effort").unwrap();
        let mode_setting = cx.debug_bounds("chat-setting-mode").unwrap();
        let usage = cx.debug_bounds("chat-usage").unwrap();
        assert_eq!(
            model.center().y,
            mode_setting.center().y,
            "{mode:?}: settings stay on one line"
        );
        assert_eq!(
            effort.center().y,
            mode_setting.center().y,
            "{mode:?}: effort stays on the same line"
        );
        assert!(
            (usage.center().y - mode_setting.center().y).abs() <= px(1.),
            "{mode:?}: usage stays on the same line"
        );
        assert!(
            options.right() <= usage.left(),
            "{mode:?}: settings keep clear of usage"
        );
        if !matches!(mode, ChatLayoutMode::Bubbles | ChatLayoutMode::IMessage) {
            let attach = cx.debug_bounds("chat-attach").unwrap();
            let stop = cx.debug_bounds("chat-stop").unwrap();
            assert_eq!(attach.center().y, stop.center().y, "{mode:?}: one row");
            assert!(
                (usage.center().y - stop.center().y).abs() <= px(1.),
                "{mode:?}: usage beside stop"
            );
            assert!(usage.right() <= stop.left(), "{mode:?}");
            assert_eq!(
                options.size.height, attach.size.height,
                "{mode:?}: footer stays one line tall"
            );
            assert!(
                footer.size.height <= stop.size.height + px(12.),
                "{mode:?}: footer stays one line tall ({footer:?})"
            );
        }
    }
}

/// When narrow panes clip trailing footer controls, scrolling the options row
/// sideways brings hidden controls into view so their click actions run.
#[gpui::test]
fn hidden_footer_settings_can_be_scrolled_into_view_and_clicked(cx: &mut TestAppContext) {
    for &mode in ChatLayoutMode::ALL {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        let program = Program::new();
        let mut transcript = Transcript::new("Antigravity");
        transcript.status = Status::Working;
        transcript.auto_accept = false;
        transcript.entries = vec![agent(1, "Looking.")];
        transcript.harnesses = Some(Harnesses {
            available: vec![Agent::Claude, Agent::Codex],
            current: Some(Agent::Claude),
        });
        transcript.usage = Some(Usage {
            used: 253_500,
            size: 1_000_000,
            cost: None,
        });
        transcript.options = [
            (
                "model",
                OptionCategory::Model,
                "Opus 5.5 (recommended) with a long model name",
            ),
            ("effort", OptionCategory::ThoughtLevel, "High"),
            ("mode", OptionCategory::Mode, "Auto"),
            ("extra", OptionCategory::Other, "Verbose"),
        ]
        .into_iter()
        .map(|(id, category, name)| ConfigOption {
            id: id.into(),
            category,
            name: id.into(),
            description: None,
            kind: OptionKind::Select {
                choices: vec![Choice {
                    id: "selected".into(),
                    name: name.into(),
                    description: None,
                    group: None,
                }],
                current: "selected".into(),
            },
        })
        .collect();
        let mut stream = attach_with(
            &view,
            &program,
            ServerMessage::Snapshot {
                cursor: cursor(1, 0),
                transcript: Box::new(transcript),
            },
            cx,
        );
        switch(&view, mode, cx);
        view.update(cx, |view, cx| {
            view.config.chat.max_width = 320;
            cx.notify();
        });
        poll(&view, &program, cx);

        let options = cx.debug_bounds("chat-settings-options").unwrap();
        let before = cx.debug_bounds("chat-auto-accept").unwrap();
        assert!(
            before.right() > options.right(),
            "{mode:?}: trailing setting starts clipped past the scroll viewport ({before:?} vs {options:?})"
        );

        cx.simulate_event(ScrollEvent {
            position: options.center(),
            delta: ScrollDelta::Pixels(point(px(-1_000.), px(0.))),
            ..Default::default()
        });
        poll(&view, &program, cx);

        let after = cx.debug_bounds("chat-auto-accept").unwrap();
        assert!(
            after.left() < before.left(),
            "{mode:?}: scrolling sideways moves the hidden setting left ({before:?} -> {after:?})"
        );
        assert!(
            after.left() >= options.left() && after.right() <= options.right(),
            "{mode:?}: scrolled setting fits inside the viewport ({after:?} vs {options:?})"
        );

        cx.simulate_click(after.center(), Modifiers::default());
        poll(&view, &program, cx);
        match read(&mut stream) {
            Some(ClientMessage::Command {
                command: Command::SetAutoAccept { on: true },
                ..
            }) => {}
            other => panic!("{mode:?}: expected SetAutoAccept(true), got {other:?}"),
        }
    }
}
