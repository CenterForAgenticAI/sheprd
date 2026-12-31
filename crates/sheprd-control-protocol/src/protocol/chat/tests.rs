#![allow(clippy::unwrap_used)]
use super::*;
use crate::protocol::{Call, Caller, Request, Response};

#[test]
fn chat_requests_have_a_stable_wire_form() {
    let op = ChatOp::Inbox {
        pane: Some("p".into()),
        action: Some(sheprd_remote_control::control::inbox::Action::Wake),
        until_ms: None,
    };
    assert_eq!(
        serde_json::from_str::<ChatOp>(&serde_json::to_string(&op).unwrap()).unwrap(),
        op
    );

    let request = Request::Chat(Call {
        caller: Caller::default(),
        op: ChatOp::View {
            switch: Switch::Off,
            pane: Some("w1:p2".into()),
        },
    });
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(
        text,
        r#"{"method":"chat","caller":{"pane_id":null,"workspace_id":null,"daemon_socket":null},"op":{"op":"view","switch":"off","pane":"w1:p2"}}"#
    );
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    let status: Request =
        serde_json::from_str(r#"{"method":"chat","caller":{},"op":{"op":"status"}}"#).unwrap();
    assert!(matches!(
        status,
        Request::Chat(Call {
            op: ChatOp::Status,
            ..
        })
    ));
    for invalid in [
        r#"{"method":"chat","caller":{},"op":{"op":"prompt","text":"x"}}"#,
        r#"{"method":"chat","caller":{},"op":{"op":"view","switch":"on","path":"/tmp/x"}}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn chat_link_accepts_a_pane_or_thread_selector() {
    let op: ChatOp = serde_json::from_str(r#"{"op":"link","pane":"core:t7"}"#).unwrap();
    assert_eq!(
        op,
        ChatOp::Link {
            pane: Some("core:t7".into()),
            thread: None
        }
    );
    let op = ChatOp::Link {
        pane: None,
        thread: Some("0123abcd-0123-4567-89ab-0123456789ab".into()),
    };
    assert_eq!(
        serde_json::from_value::<ChatOp>(serde_json::to_value(&op).unwrap()).unwrap(),
        op
    );
}

#[test]
fn chat_link_reply_keeps_its_flat_wire_form() {
    let reference = "[Sheprd chat · Login · Studio](sheprd://chat/core:t7?on=ssh:studio)";
    let reply = Reply::Link(Box::new(LinkInfo {
        reference: reference.into(),
        host: "ssh:studio".into(),
        pane_id: "core:t7".into(),
        thread_id: None,
        session_id: None,
    }));
    let value = serde_json::json!({
        "kind": "link", "reference": reference, "host": "ssh:studio",
        "pane_id": "core:t7", "thread_id": null, "session_id": null
    });
    assert_eq!(serde_json::to_value(&reply).unwrap(), value);
    assert_eq!(serde_json::from_value::<Reply>(value).unwrap(), reply);
}

#[test]
fn chat_replies_round_trip() {
    for reply in [
        Reply::Chats {
            chats: vec![ChatInfo {
                creator_pane_id: Some("w2:p2".into()),
                backend: None,
                service: None,
                pane_id: "w1:p1".into(),
                agent: "Claude".into(),
                status: "working".into(),
                asleep: true,
                attached: true,
                shown: true,
                permissions: 1,
                queued: 0,
                model: None,
                input_mode: InputMode::Chat,
                session_id: None,
                context: None,
            }],
        },
        Reply::View {
            pane_id: "w1:p1".into(),
            shown: false,
        },
        Reply::Voice {
            pane_id: "w1:p1".into(),
            on: true,
        },
    ] {
        let response = Response::Chat { reply };
        let text = serde_json::to_string(&response).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), response);
    }
}

#[test]
fn chat_new_has_a_stable_wire_form() {
    let request = Request::Chat(Call {
        caller: Caller::default(),
        op: ChatOp::New {
            model: None,
            no_push: false,
            agent: Some("claude".into()),
            pane: None,
            prompt: None,
        },
    });
    let text = serde_json::to_string(&request).unwrap();
    assert!(
        text.ends_with(r#""op":{"op":"new","agent":"claude","pane":null}}"#),
        "{text}"
    );
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    // No agent: the caller's chat's own.
    let like = serde_json::from_str::<ChatOp>(r#"{"op":"new","pane":"w1:p2"}"#).unwrap();
    assert_eq!(
        like,
        ChatOp::New {
            model: None,
            no_push: false,
            agent: None,
            pane: Some("w1:p2".into()),
            prompt: None,
        }
    );
    let started = Response::Chat {
        reply: Reply::Started {
            agent: "claude".into(),
        },
    };
    let text = serde_json::to_string(&started).unwrap();
    assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), started);
}

#[test]
fn chat_convert_has_a_stable_wire_form() {
    let op: ChatOp = serde_json::from_str(r#"{"op":"convert"}"#).unwrap();
    assert_eq!(op, ChatOp::Convert { pane: None });
    assert_eq!(op.wait_seconds(), CONVERT_WAIT_SECONDS);
    let reply = Reply::Converting {
        agent: "claude".into(),
        pane_id: "w1:p1".into(),
    };
    let text = serde_json::to_string(&reply).unwrap();
    assert_eq!(
        text,
        r#"{"kind":"converting","agent":"claude","pane_id":"w1:p1"}"#
    );
    assert_eq!(serde_json::from_str::<Reply>(&text).unwrap(), reply);
}

mod brief;
mod resume;
mod shortcuts;
mod suggestions;
mod switch;

#[test]
fn chat_voice_has_a_stable_wire_form() {
    let request = Request::Chat(Call {
        caller: Caller::default(),
        op: ChatOp::Voice {
            switch: Switch::On,
            pane: Some("core:t7".into()),
        },
    });
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(
        text,
        r#"{"method":"chat","caller":{"pane_id":null,"workspace_id":null,"daemon_socket":null},"op":{"op":"voice","switch":"on","pane":"core:t7"}}"#
    );
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    let reply = serde_json::to_string(&Reply::Voice {
        pane_id: "core:t7".into(),
        on: false,
    })
    .unwrap();
    assert_eq!(reply, r#"{"kind":"voice","pane_id":"core:t7","on":false}"#);
}
