use super::*;
use gpui::px;
use sheprd_chat_protocol::{
    Agent, Choice, ConfigOption, Harnesses, OptionCategory, OptionKind, Usage,
};

/// When the last setting almost fits, it stays on the first line and
/// truncates its label rather than wrapping onto a line of its own.
#[gpui::test]
fn settings_stay_on_one_line_when_they_fit(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![agent(1, "Looking.")];
    transcript.usage = Some(Usage {
        used: 69_500,
        size: 1_000_000,
        cost: None,
    });
    transcript.options = [
        ("model", OptionCategory::Model, "Opus 5.5"),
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
            choices: vec![
                Choice {
                    id: "selected".into(),
                    name: name.into(),
                    description: None,
                    group: None,
                },
                Choice {
                    id: "other".into(),
                    name: "Other".into(),
                    description: None,
                    group: None,
                },
            ],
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
    ] {
        switch(&view, mode, cx);
        view.update(cx, |view, cx| {
            view.config.chat.max_width = 900;
            cx.notify();
        });
        poll(&view, &program, cx);
        let attach = cx.debug_bounds("chat-attach").unwrap();
        let mode_setting = cx.debug_bounds("chat-setting-mode").unwrap();
        let usage = cx.debug_bounds("chat-usage").unwrap();
        assert!(
            mode_setting.top() < attach.bottom(),
            "{mode:?}: the settings stay on the first line"
        );
        assert!(
            mode_setting.right() <= usage.left(),
            "{mode:?}: the last setting truncates short of usage"
        );
    }
}

/// With agent switcher, model, effort, mode, and auto-accepting all present
/// alongside a 6-digit usage readout and Stop, every control stays on one line
/// inside the default 800px reading column.
#[gpui::test]
fn agent_picker_and_auto_accepting_fit_on_one_line_at_default_width(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Antigravity");
    transcript.status = Status::Working;
    transcript.auto_accept = true;
    transcript.entries = vec![agent(1, "Looking.")];
    transcript.harnesses = Some(Harnesses {
        available: vec![Agent::Claude, Agent::Codex],
        current: Some(Agent::Claude),
    });
    transcript.usage = Some(Usage {
        used: 185_400,
        size: 1_000_000,
        cost: None,
    });
    transcript.options = [
        ("model", OptionCategory::Model, "Gemini 4 Neon"),
        ("effort", OptionCategory::ThoughtLevel, "High"),
        ("mode", OptionCategory::Mode, "Auto"),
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
    ] {
        switch(&view, mode, cx);
        view.update(cx, |view, cx| {
            view.config.chat.max_width = 800;
            cx.notify();
        });
        poll(&view, &program, cx);
        let options = cx.debug_bounds("chat-settings-options").unwrap();
        let stop = cx.debug_bounds("chat-stop").unwrap();
        let usage = cx.debug_bounds("chat-usage").unwrap();
        let auto_accept = cx.debug_bounds("chat-auto-accept").unwrap();
        let attach = cx.debug_bounds("chat-attach").unwrap();
        assert_eq!(
            options.size.height, attach.size.height,
            "{mode:?}: one line"
        );
        assert!(
            (auto_accept.center().y - stop.center().y).abs() <= px(1.),
            "{mode:?}: auto-accepting stays on the same line"
        );
        assert!(
            auto_accept.right() <= options.right(),
            "{mode:?}: auto-accepting fits without scrolling ({auto_accept:?} vs {options:?})"
        );
        assert!(options.right() <= usage.left(), "{mode:?}: clear of usage");
    }
}
