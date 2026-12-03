use super::*;
use crate::actions::Chat;

fn chat_request(program: &str) -> DispatchRequest {
    DispatchRequest {
        chat: Some(Chat {
            argv: vec![program.into(), "--choose".into(), "claude".into()],
        }),
        ..request()
    }
}

/// The brief file the typed line names.
fn brief_of(call: &str) -> PathBuf {
    let (_, rest) = call.split_once("'--brief-file' '").unwrap();
    PathBuf::from(rest.split('\'').next().unwrap())
}

#[test]
fn a_chat_dispatch_types_the_chat_with_its_prompt_as_brief() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let done = perform(
        &site,
        &Action::Dispatch(Box::new(chat_request("/app/herdr-acp"))),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(done, Done::Started);
    let calls = calls(dir.path());
    // No terminal agent starts, and nothing is typed after the chat.
    assert!(
        !calls.iter().any(|call| call.starts_with("agent ")),
        "{calls:?}"
    );
    let run = calls.last().unwrap();
    assert!(
        run.starts_with(
            "pane run p9  sh -c 'exec \"$0\" \"$@\"' '/app/herdr-acp' '--choose' '--brief-file' '"
        ),
        "{run}"
    );
    assert!(run.ends_with("' 'claude'"), "{run}");
    // Named before the chat starts.
    let tab = calls
        .iter()
        .position(|call| call == "tab rename t9 #377 Fix the icons")
        .unwrap();
    assert!(tab < calls.len() - 1);
    let brief = brief_of(run);
    assert_eq!(
        std::fs::read_to_string(&brief).unwrap(),
        request().prompt,
        "sheprd-acp would read and delete it"
    );
    std::fs::remove_file(brief).unwrap();

    let store = Store::open(&site.database).unwrap();
    let run = store.runs().unwrap().remove(0);
    assert_eq!(
        (run.state, run.agent.as_str()),
        (RunState::Running, "claude")
    );
}

#[test]
fn a_chat_that_did_not_start_leaves_no_brief() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "refused-acp");
    let error = perform(
        &site,
        &Action::Dispatch(Box::new(chat_request("/app/refused-acp"))),
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Script { .. }), "{error:?}");
    let calls = calls(dir.path());
    let run = calls
        .iter()
        .find(|call| call.starts_with("pane run p9 "))
        .unwrap();
    assert!(!brief_of(run).exists());
}

#[test]
fn a_chat_is_only_dispatched_to_this_machines_herdr_1() {
    let dir = tempfile::tempdir().unwrap();
    let site = site(dir.path(), "");
    let request = DispatchRequest {
        terminals: Terminals::Herdr2,
        ..chat_request("/app/herdr-acp")
    };
    let error = perform(
        &site,
        &Action::Dispatch(Box::new(request)),
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(matches!(error, Error::ChatElsewhere), "{error:?}");
    // Refused before anything is created.
    assert!(calls(dir.path()).is_empty());
}
