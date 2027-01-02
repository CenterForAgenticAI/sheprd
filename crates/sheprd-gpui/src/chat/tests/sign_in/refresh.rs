use super::*;
use crate::chat::chats::SendButton;
use sheprd_chat_protocol::{Agent, Choice, ConfigOption, OptionCategory, OptionKind};

fn options(current: &str) -> Vec<ConfigOption> {
    vec![
        ConfigOption {
            category: OptionCategory::Model,
            id: "model".into(),
            name: "Model".into(),
            description: None,
            kind: OptionKind::Select {
                current: current.into(),
                choices: [("opaque-east", "east"), ("opaque-west", "west")]
                    .into_iter()
                    .map(|(id, host)| Choice {
                        id: id.into(),
                        name: "Studio · demo-chat".into(),
                        group: None,
                        description: Some(format!("https://{host}.example.test/v1")),
                    })
                    .collect(),
            },
        },
        ConfigOption {
            category: OptionCategory::Other,
            id: "refresh_models".into(),
            name: "Refresh models".into(),
            description: None,
            kind: OptionKind::Toggle { current: false },
        },
    ]
}

pub(in crate::chat::tests) fn moltis_models(current: &str) -> ServerMessage {
    let mut transcript = Transcript::new(Agent::Moltis.display_name());
    transcript.options = options(current);
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "The release notes are ready for review.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn inactive_pane_accepts_fresh_options_but_times_out_without_them(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = overlay::attach_with(&view, &program, moltis_models("opaque-east"), cx);
    view.update(cx, |w, _| {
        let pane = w.chats.pane_mut("w1:p1").unwrap();
        let now = Instant::now();
        let late = now + Duration::from_secs(30);
        assert!(pane.request_models(None, now));
        assert_eq!(pane.send_button("draft"), SendButton::Off);
        pane.session
            .receive(change(
                Change::Options {
                    options: options("opaque-east"),
                },
                cursor(1, 1),
            ))
            .unwrap();
        assert!(pane.follow_models(late));
        assert!(pane.model_warning().is_none());
        assert_eq!(pane.send_button("draft"), SendButton::Send);
        assert!(pane.request_models(None, now));
        assert!(pane.follow_models(late));
        assert!(!pane.updating_models());
        assert!(pane.model_warning().is_some());
        assert_eq!(pane.send_button("draft"), SendButton::Off);
    });
}
