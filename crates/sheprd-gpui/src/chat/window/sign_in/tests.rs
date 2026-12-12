//! A sign-in started here opens its page and copies its code once each is
//! known, ignores the state its click replaced, and never acts on a page
//! off the agent's own sites.

use super::{Started, Step, step, trusted};
use sheprd_chat_protocol::{AuthPrompt, AuthState};

const PAGE: &str = "https://auth.openai.com/codex/device";

fn codex(state: AuthState) -> AuthPrompt {
    AuthPrompt {
        agent: "codex".into(),
        agent_name: "Codex".into(),
        methods: Vec::new(),
        state,
    }
}

fn progress(url: Option<&str>, code: Option<&str>) -> AuthPrompt {
    codex(AuthState::InProgress {
        method_id: "device_auth".into(),
        url: url.map(Into::into),
        user_code: code.map(Into::into),
        instructions: String::new(),
        expects_code: false,
        code_label: None,
    })
}

fn failed() -> AuthPrompt {
    codex(AuthState::Failed {
        message: "timed out".into(),
    })
}

#[test]
fn a_retry_waits_past_the_failure_it_replaced() {
    let mut started = Started::new("device_auth", Some(&failed()));
    let stale = step(&mut started, Some(&failed()));
    assert_eq!(
        stale,
        Step {
            keep: true,
            ..Step::default()
        }
    );
    let answered = step(&mut started, Some(&progress(Some(PAGE), Some("AB-12"))));
    assert_eq!(answered.open.as_deref(), Some(PAGE));
    assert_eq!(answered.copy.as_deref(), Some("AB-12"));
}

#[test]
fn a_code_after_the_page_is_still_copied_once() {
    let mut started = Started::new("device_auth", None);
    let page = step(&mut started, Some(&progress(Some(PAGE), None)));
    assert_eq!(page.open.as_deref(), Some(PAGE));
    assert_eq!(page.copy, None);
    assert!(page.keep);
    let code = step(&mut started, Some(&progress(Some(PAGE), Some("AB-12"))));
    assert_eq!(code.open, None, "the page opens once");
    assert_eq!(code.copy.as_deref(), Some("AB-12"));
    let again = step(&mut started, Some(&progress(Some(PAGE), Some("AB-12"))));
    assert_eq!((again.open, again.copy), (None, None));
}

#[test]
fn a_page_off_the_agents_sites_neither_opens_nor_copies() {
    for url in [
        "vscode://open?file=/etc/passwd",
        "file:///etc/passwd",
        "http://auth.openai.com/device",
        "https://openai.com.evil.example/device",
        "https://user@auth.openai.com/device",
    ] {
        let mut started = Started::new("device_auth", None);
        let step = step(&mut started, Some(&progress(Some(url), Some("AB-12"))));
        assert_eq!((step.open, step.copy), (None, None), "{url}");
        assert!(!trusted("codex", url), "{url}");
    }
    assert!(!trusted("not-an-agent", PAGE));
}

#[test]
fn a_sign_in_that_moves_on_is_let_go() {
    let mut started = Started::new("device_auth", None);
    assert!(!step(&mut started, None).keep);
    let mut started = Started::new("device_auth", None);
    assert!(!step(&mut started, Some(&failed())).keep);
    let mut started = Started::new("api_key", None);
    assert!(!step(&mut started, Some(&progress(Some(PAGE), None))).keep);
}
