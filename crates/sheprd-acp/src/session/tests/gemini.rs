use sheprd_chat_protocol::{OptionCategory, OptionValue};

use super::*;

fn gemini_config() -> Config {
    Config {
        agent: "Gemini".to_owned(),
        gemini_auth_method: Some("oauth-personal".to_owned()),
        harness: Some(Agent::Gemini),
        login_hint: Some("run `gemini` once to sign in".to_owned()),
        ..config()
    }
}

fn gemini_init_result() -> Value {
    json!({
        "protocolVersion": 1,
        "agentCapabilities": {"loadSession": true},
        "authMethods": [
            {"id": "oauth-personal", "name": "Log in with Google"},
            {"id": "gemini-api-key", "name": "Gemini API key"},
            {"id": "vertex-ai", "name": "Vertex AI"}
        ]
    })
}

#[test]
fn gemini_authenticates_when_new_session_requires_sign_in() {
    let mut harness = harness_with(gemini_config());
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());

    // First session/new fails with auth_required; session runs ACP authenticate.
    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(
        first_new,
        wire::Error::auth_required().data(json!("missing key")),
    );
    let auth = harness.last_request("authenticate");
    assert_eq!(auth["params"]["methodId"], "oauth-personal");
    // Gemini CLI's authenticate handler returns null on success.
    harness.respond(auth["id"].as_i64().unwrap(), Value::Null);

    let retry_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    assert_ne!(retry_new, first_new);
    harness.respond(
        retry_new,
        json!({
            "sessionId": "gemini-1",
            "modes": {
                "currentModeId": "default",
                "availableModes": [{"id": "default", "name": "Default"}]
            },
            "models": {
                "currentModelId": "gemini-2.5-pro",
                "availableModels": [
                    {"modelId": "gemini-2.5-pro", "name": "Gemini 2.5 Pro"},
                    {"modelId": "gemini-2.5-flash", "name": "Gemini 2.5 Flash"}
                ]
            }
        }),
    );

    assert_eq!(harness.transcript().status, Status::Idle);
    assert_eq!(
        harness.transcript().session.as_ref().unwrap().id,
        "gemini-1"
    );
    assert_eq!(
        harness
            .transcript()
            .option(OptionCategory::Model)
            .unwrap()
            .current_name(),
        "Gemini 2.5 Pro"
    );

    // Changing the model on a legacy `models` server uses `session/set_model`.
    harness.command(
        0,
        Command::SetOption {
            id: "model".into(),
            value: OptionValue::Choice {
                id: "gemini-2.5-flash".into(),
            },
        },
    );
    let set_model = harness.last_request("session/set_model");
    assert_eq!(set_model["params"]["sessionId"], "gemini-1");
    assert_eq!(set_model["params"]["modelId"], "gemini-2.5-flash");
    harness.respond(set_model["id"].as_i64().unwrap(), json!({}));
    assert_eq!(
        harness
            .transcript()
            .option(OptionCategory::Model)
            .unwrap()
            .current_name(),
        "Gemini 2.5 Flash"
    );
}

#[test]
fn gemini_auth_failure_reports_hint_and_reason_without_looping() {
    let mut harness = harness_with(gemini_config());
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());

    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(
        first_new,
        wire::Error::new(
            wire::Error::auth_required().code.into(),
            "Gemini API key is missing or not configured.",
        ),
    );
    let auth = harness.last_request("authenticate");
    harness.fail(
        auth["id"].as_i64().unwrap(),
        wire::Error::new(
            wire::Error::auth_required().code.into(),
            "Browser sign-in cancelled",
        ),
    );

    let Status::Failed { message, .. } = &harness.transcript().status else {
        panic!("expected failure");
    };
    assert!(
        message.contains("run `gemini` once to sign in"),
        "{message}"
    );
    assert!(message.contains("Browser sign-in cancelled"), "{message}");
    assert!(harness.sent().is_empty());
}

#[test]
fn a_browser_sign_in_that_waits_is_explained_once() {
    let mut harness = harness_with(gemini_config());
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());
    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(first_new, wire::Error::auth_required());
    let auth = harness.last_request("authenticate")["id"].as_i64().unwrap();
    let due = harness.session.next_tick().expect("the wait is timed");
    // A saved login answers before then; nothing is said early.
    harness
        .session
        .tick(due - std::time::Duration::from_millis(1));
    assert!(harness.notices().is_empty());
    harness.session.tick(due);
    let (level, text) = &harness.notices()[0];
    assert_eq!(*level, NoticeLevel::Info);
    assert_eq!(
        text,
        "Gemini is waiting for you to finish signing in, in the browser page it opened. \
         If no page opened, run `gemini` once to sign in."
    );
    assert_eq!(harness.session.next_tick(), None, "said once");
    assert!(
        harness.session.transcript().auth.is_some(),
        "interactive auth card offered while browser sign-in waits"
    );
    harness
        .session
        .tick(due + std::time::Duration::from_secs(60));
    assert_eq!(harness.notices().len(), 1);
    // Finishing the sign-in clears the auth card, replaces the wait notice
    // while the session opens, then settles it once the session is ready.
    harness.respond(auth, Value::Null);
    assert!(harness.session.transcript().auth.is_none());
    let retry_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    assert_ne!(retry_new, first_new);
    assert_eq!(
        harness.notices(),
        vec![(
            NoticeLevel::Info,
            "Signed in to Gemini. Starting session…".to_owned(),
        )]
    );
    harness.respond(retry_new, json!({"sessionId": "gemini-after-login"}));
    assert_eq!(harness.transcript().status, Status::Idle);
    assert_eq!(
        harness.notices(),
        vec![(NoticeLevel::Info, "Signed in to Gemini.".to_owned())]
    );
}

#[test]
fn a_session_open_failure_after_sign_in_settles_the_progress_notice() {
    let mut harness = harness_with(gemini_config());
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());
    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(first_new, wire::Error::auth_required());
    let auth = harness.last_request("authenticate")["id"].as_i64().unwrap();
    let due = harness.session.next_tick().expect("the wait is timed");
    harness.session.tick(due);

    harness.respond(auth, Value::Null);
    assert_eq!(
        harness.notices(),
        vec![(
            NoticeLevel::Info,
            "Signed in to Gemini. Starting session…".to_owned(),
        )]
    );

    let retry_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(retry_new, wire::Error::internal_error());
    assert_eq!(harness.notices().len(), 2);
    assert_eq!(
        harness.notices()[0],
        (NoticeLevel::Info, "Signed in to Gemini.".to_owned())
    );
    assert_eq!(harness.notices()[1].0, NoticeLevel::Error);
}

#[test]
fn antigravity_browser_sign_in_reports_completion() {
    let mut harness = harness_with(Config {
        agent: "Antigravity".to_owned(),
        antigravity_auth_method: Some("oauth-google".to_owned()),
        harness: Some(Agent::Antigravity),
        login_hint: Some("run `agy acp --login` to sign in with Google".to_owned()),
        ..config()
    });
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(
        init_id,
        json!({
            "protocolVersion": 1,
            "agentCapabilities": {"loadSession": true},
            "authMethods": [
                {"id": "oauth-google", "name": "Google"}
            ]
        }),
    );

    let auth = harness.last_request("authenticate")["id"].as_i64().unwrap();
    let due = harness.session.next_tick().expect("the wait is timed");
    harness.session.tick(due);
    assert_eq!(
        harness.notices(),
        vec![(
            NoticeLevel::Info,
            "Antigravity is waiting for you to finish signing in, in the browser page it opened. \
             If no page opened, run `agy acp --login` to sign in with Google."
                .to_owned(),
        )]
    );

    harness.respond(auth, Value::Null);
    assert_eq!(
        harness.notices(),
        vec![(
            NoticeLevel::Info,
            "Signed in to Antigravity. Starting session…".to_owned(),
        )]
    );

    let new_session = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.respond(new_session, json!({"sessionId": "agy-1"}));
    assert_eq!(harness.transcript().status, Status::Idle);
    assert_eq!(
        harness.notices(),
        vec![(NoticeLevel::Info, "Signed in to Antigravity.".to_owned())]
    );
}

#[test]
fn a_sign_in_answered_at_once_says_nothing() {
    let mut harness = harness_with(gemini_config());
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());
    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(first_new, wire::Error::auth_required());
    let auth = harness.last_request("authenticate")["id"].as_i64().unwrap();
    harness.respond(auth, Value::Null);
    assert_eq!(harness.session.next_tick(), None);
    assert!(harness.notices().is_empty());
}

#[test]
fn an_exit_while_waiting_for_sign_in_clears_the_wait_notice() {
    let mut harness = harness_with(gemini_config());
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());
    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(first_new, wire::Error::auth_required());
    let due = harness.session.next_tick().expect("the wait is timed");
    harness.input(Input::AgentExited {
        code: Some(1),
        harness: HarnessId::default(),
        stderr: Vec::new(),
    });
    assert_eq!(harness.session.next_tick(), None);
    harness.session.tick(due);
    assert_eq!(harness.notices().len(), 1);
    assert_eq!(harness.notices()[0].0, NoticeLevel::Error);
}

#[test]
fn a_non_browser_auth_method_does_not_explain_a_browser_wait() {
    for method in ["vertex-ai", "gemini-api-key"] {
        let mut harness = harness_with(Config {
            gemini_auth_method: Some(method.to_owned()),
            ..gemini_config()
        });
        harness.session.start();
        let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
        harness.respond(init_id, gemini_init_result());
        let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
        harness.fail(first_new, wire::Error::auth_required());
        let auth = harness.last_request("authenticate");
        assert_eq!(auth["params"]["methodId"], method);
        assert_eq!(harness.session.next_tick(), None);
        harness
            .session
            .tick(std::time::Instant::now() + std::time::Duration::from_secs(60));
        assert!(harness.notices().is_empty());
    }
}

#[test]
fn saving_a_gemini_api_key_switches_auth_method_off_oauth() {
    let mut harness = harness_with(gemini_config());
    harness
        .session
        .apply_saved_api_key_method(Agent::Gemini, "GEMINI_API_KEY");
    harness.session.start();
    let init_id = harness.last_request("initialize")["id"].as_i64().unwrap();
    harness.respond(init_id, gemini_init_result());
    let first_new = harness.last_request("session/new")["id"].as_i64().unwrap();
    harness.fail(first_new, wire::Error::auth_required());
    let auth = harness.last_request("authenticate");
    assert_eq!(auth["params"]["methodId"], "gemini-api-key");
}
