use super::*;
use crate::control::ErrorCode;

#[test]
fn uncertain_replies_never_create_a_fallback_copy() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("feedback.md");
    for error in [
        crate::Error::from(crate::control::Error::Rejected {
            code: ErrorCode::Timeout,
            message: "UI still has the request".into(),
        }),
        crate::Error::from(crate::control::Error::NoResponse),
        crate::Error::Io(std::io::ErrorKind::TimedOut.into()),
        crate::Error::Io(std::io::ErrorKind::BrokenPipe.into()),
    ] {
        let sent = deliver("notes".into(), Some(&path), |_| Err(error)).unwrap();
        assert!(matches!(sent, Sent::Unconfirmed { .. }));
        assert!(sent.status().contains("Delivery unconfirmed"));
        assert!(!path.exists());
    }
}

#[test]
fn an_older_apps_explicit_rejection_still_uses_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("feedback.md");
    let sent = deliver("notes".into(), Some(&path), |_| {
        Err(crate::control::Error::Rejected {
            code: ErrorCode::InvalidRequest,
            message: "unknown method notes.send".into(),
        }
        .into())
    })
    .unwrap();
    assert!(matches!(sent, Sent::File { .. }));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "notes");
}

/// A chat the notes could not reach, or that refused them, leaves them in
/// the file, and the status line says why; one that may have taken them
/// leaves no second copy.
#[test]
fn a_chat_that_did_not_take_the_notes_uses_the_file() {
    use crate::chat::pull_requests::Error;
    use sheprd_chat_protocol::Rejection;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("feedback.md");
    for (error, why) in [
        (
            Error::Connect(std::io::ErrorKind::NotFound.into()),
            "the chat is not running or cannot be reached",
        ),
        (Error::Rejected(Rejection::NotReady), "the chat refused"),
    ] {
        let sent = deliver("notes".into(), Some(&path), |_| Err(error.into())).unwrap();
        assert!(matches!(sent, Sent::File { .. }), "{sent:?}");
        assert!(sent.status().contains(why), "{}", sent.status());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "notes");
        std::fs::remove_file(&path).unwrap();
    }
    for error in [Error::Timeout, Error::Closed] {
        let sent = deliver("notes".into(), Some(&path), |_| Err(error.into())).unwrap();
        assert!(matches!(sent, Sent::Unconfirmed { .. }), "{sent:?}");
        assert!(!path.exists());
    }
}

/// Outside any chat, pane, or terminal, the status line names that.
#[test]
fn no_agent_says_so_in_the_status_line() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("feedback.md");
    let sent = deliver("notes".into(), Some(&path), |_| {
        Err(crate::control::Error::Rejected {
            code: ErrorCode::InvalidRequest,
            message: "Not started by an agent in a Sheprd chat, a Herdr pane, or a terminal".into(),
        }
        .into())
    })
    .unwrap();
    assert_eq!(
        sent.status(),
        format!(
            "Saved to {} (Not started by an agent in a Sheprd chat, a Herdr pane, or a terminal)",
            path.display()
        )
    );
}
