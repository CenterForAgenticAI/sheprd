//! Dropped files on their way to a remote chat's host: a chip for each
//! that fills as it is sent, a progress line beneath the chips, and a cancel
//! that stops the copy without disturbing the single-line composer footer.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{config::ChatLayoutMode, upload_chips::Upload};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Choice, ConfigOption, OptionCategory, OptionKind, Usage};
use sheprd_client::ConnectTarget;

fn idle() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Hi.")];
    transcript.usage = Some(Usage {
        used: 0,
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
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn each_file_copying_to_the_host_shows_its_progress_and_can_be_cancelled(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    poll(&view, &program, cx);
    // Seeded as the worker leaves it, on a chat whose agent runs on a host;
    // polling again would rebind the pane to the fixture's local route.
    view.update(cx, |view, cx| {
        let route = Route::Ssh("penso@r-c122c28593608ee9.sheprd.invalid".into());
        let pane = view.chats.panes_mut().next().unwrap();
        pane.target.route = route.clone();
        // The first file is out, the second halfway, the third waits.
        pane.uploads.push(Upload::sample(
            &["crash.log", "shot.png", "trace.json"],
            vec![2_000_000, 8_000_000, 2_000_000],
            6_000_000,
        ));
        pane.uploading = 3;
        view.chats.set_selected_route(Some(route));
        view.redraw_terminal(cx);
        cx.notify();
    });
    cx.run_until_parked();
    for &mode in ChatLayoutMode::ALL {
        view.update(cx, |view, cx| {
            view.set_chat_layout_with(mode, |_| Ok(()), cx);
        });
        cx.run_until_parked();
        for chip in ["chat-upload-0", "chat-upload-1", "chat-upload-2"] {
            assert!(cx.debug_bounds(chip).is_some(), "{mode:?}: {chip}");
        }
        assert!(cx.debug_bounds("chat-upload-3").is_none(), "{mode:?}");
        // The batch's own chips stand in for the old "Copying 3 files" one.
        assert!(cx.debug_bounds("chat-uploading").is_none(), "{mode:?}");
        let status = cx.debug_bounds("chat-upload-status").unwrap();
        let draft = cx.debug_bounds("chat-composer").unwrap();
        assert!(
            status.bottom() <= draft.top(),
            "{mode:?}: upload status stays with the chips above the draft"
        );
        let options = cx.debug_bounds("chat-settings-options").unwrap();
        let model = cx.debug_bounds("chat-setting-model").unwrap();
        let effort = cx.debug_bounds("chat-setting-effort").unwrap();
        let mode_setting = cx.debug_bounds("chat-setting-mode").unwrap();
        let auto_accept = cx.debug_bounds("chat-auto-accept").unwrap();
        assert!(
            options.size.height <= gpui::px(28.),
            "{mode:?}: footer buttons stay on one line while uploading ({options:?})"
        );
        for (name, control) in [
            ("effort", effort),
            ("mode", mode_setting),
            ("auto-accept", auto_accept),
        ] {
            assert!(
                (control.center().y - model.center().y).abs() <= gpui::px(1.),
                "{mode:?}: {name} stays aligned on the single footer line"
            );
        }
        if !matches!(mode, ChatLayoutMode::Bubbles | ChatLayoutMode::IMessage) {
            let send = cx.debug_bounds("chat-send").unwrap();
            assert!(
                (model.center().y - send.center().y).abs() <= gpui::px(1.),
                "{mode:?}: settings stay aligned with send while uploading"
            );
        }
        if mode != ChatLayoutMode::OpenCode {
            let usage = cx.debug_bounds("chat-usage").unwrap();
            assert!(
                (usage.center().y - model.center().y).abs() <= gpui::px(1.),
                "{mode:?}: usage stays aligned on the single footer line"
            );
            assert!(
                options.right() <= usage.left(),
                "{mode:?}: settings keep clear of usage while uploading"
            );
        }
    }

    let cancel = cx.debug_bounds("chat-upload-cancel-2").unwrap();
    cx.simulate_click(cancel.center(), Modifiers::default());
    view.read_with(cx, |view, _| {
        let pane = view.chats.panes().next().unwrap();
        assert!(pane.uploads[0].cancelled());
    });
}

#[gpui::test]
fn upload_status_uses_saved_endpoint_label_instead_of_raw_relay_target(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let relay = "penso@r-c122c28593608ee9.sheprd.invalid";
    view.update(cx, |view, _| {
        view.endpoints[0].label = "m4max".into();
        view.endpoints[0].connection.target = ConnectTarget::Ssh {
            target: relay.into(),
            session: "default".into(),
        };
    });
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.chat_host_label(&Route::Ssh(relay.into())).as_deref(),
            Some("m4max")
        );
        assert_eq!(
            view.chat_host_label(&Route::Ssh("devbox".into()))
                .as_deref(),
            Some("devbox")
        );
        assert_eq!(view.chat_host_label(&Route::Local), None);
    });
    // Blank endpoint labels fall back to the raw SSH target.
    view.update(cx, |view, _| {
        view.endpoints[0].label = "   ".into();
    });
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.chat_host_label(&Route::Ssh(relay.into())).as_deref(),
            Some(relay)
        );
    });
}
