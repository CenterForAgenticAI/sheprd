use super::*;
use gpui::px;
use sheprd_chat_protocol::{Choice, ConfigOption, OptionCategory, OptionKind, Usage};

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
