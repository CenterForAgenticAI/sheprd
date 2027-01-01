//! Asking the person, in the chat the agent runs in, before this computer
//! signs with its own copy of the key. Every device that shows the chat
//! shows the question, and any of them answers it.

use crate::control::signing::object::{Kind, Signable};
use sheprd_chat_protocol::CommitAsk;

/// What the person said.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(unix), expect(dead_code, reason = "nothing asks there"))]
pub(super) enum Word {
    Sign,
    Deny,
    /// Too many already wait in the chat.
    Busy,
    /// The chat's program predates such questions.
    Outdated,
    /// Nobody answered in time, or no chat could ask.
    Silence,
}

pub(super) fn describe(
    signable: &Signable<'_>,
    repository: Option<String>,
    branch: Option<String>,
    changes: Option<String>,
) -> CommitAsk {
    let (tag, author, by) = match &signable.kind {
        Kind::Commit {
            author, committer, ..
        } => (None, *author, *committer),
        Kind::Tag { name, tagger, .. } => (Some((*name).to_owned()), *tagger, *tagger),
    };
    CommitAsk {
        tag,
        subject: signable.subject.to_owned(),
        more_lines: signable.more_lines,
        committer: by.to_owned(),
        author: (author != by).then(|| author.to_owned()),
        changes,
        repository,
        branch,
    }
}

/// Asks this process's chat. `parent` tells whether the `git` that asked
/// still waits; once it does not, the question is withdrawn.
#[cfg(unix)]
pub(super) fn ask(ask: CommitAsk, waits: impl Fn() -> bool) -> Word {
    let address = std::env::var(sheprd_chat_protocol::AGENT_CHAT_ENV)
        .ok()
        .and_then(|chat| chat.parse().ok())
        .and_then(|chat| sheprd_chat_protocol::endpoint_address(&chat));
    let Some(address) = address else {
        eprintln!("Sheprd: commits wait for your approval, and no chat is here to ask");
        return Word::Silence;
    };
    match asked(&address, ask, crate::control::signing::PATIENCE, waits) {
        Ok(word) => word,
        Err(error) => {
            eprintln!("Sheprd: could not ask for approval in the chat: {error}");
            Word::Silence
        }
    }
}

/// Chats on Windows do not use this helper.
#[cfg(not(unix))]
pub(super) fn ask(_: CommitAsk, _: impl Fn() -> bool) -> Word {
    Word::Silence
}

#[cfg(unix)]
pub(super) fn asked(
    address: &std::path::Path,
    ask: CommitAsk,
    patience: std::time::Duration,
    waits: impl Fn() -> bool,
) -> Result<Word, Box<dyn std::error::Error>> {
    use sheprd_chat_protocol::{
        ClientKind, ClientMessage, Command, CommandId, REVISION, Rejection, ServerMessage, VERSION,
        read_frame, write_frame,
    };
    use std::{
        os::unix::net::UnixStream,
        sync::mpsc::{RecvTimeoutError, channel},
        time::{Duration, Instant},
    };
    let mut writer = UnixStream::connect(address)?;
    writer.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = std::io::BufReader::new(writer.try_clone()?);
    let hello = ClientMessage::Hello {
        client: ClientKind::Cli,
        revision: REVISION,
        since: None,
        version: VERSION,
        drafts: false,
        auth: false,
        // Only the answer matters here, not the conversation.
        initial_tail: 1,
        lazy_media: true,
        viewed: false,
        reports: false,
        roles: false,
        time_limits: false,
    };
    write_frame(&mut writer, &hello)?;
    let id = CommandId::random();
    let command = Command::SignCommit { ask };
    write_frame(&mut writer, &ClientMessage::Command { command, id })?;
    let (send, receive) = channel();
    // Ends with this process, or as the chat closes the connection.
    std::thread::spawn(move || {
        let word = loop {
            match read_frame::<_, ServerMessage>(&mut reader) {
                Ok(Some(ServerMessage::Ack {
                    id: acked,
                    rejected,
                })) if acked == id => {
                    break match rejected {
                        None => Word::Sign,
                        Some(Rejection::Denied) => Word::Deny,
                        Some(Rejection::QueueFull) => Word::Busy,
                        Some(Rejection::Unsupported) => Word::Outdated,
                        Some(why) => {
                            eprintln!("Sheprd: the chat could not ask for approval: {why}");
                            Word::Silence
                        }
                    };
                }
                Ok(Some(ServerMessage::Bye { .. }) | None) | Err(_) => break Word::Silence,
                Ok(Some(_)) => {}
            }
        };
        let _ = send.send(word);
    });
    let until = Instant::now() + patience;
    while Instant::now() < until && waits() {
        match receive.recv_timeout(Duration::from_millis(500)) {
            Ok(word) => {
                let _ = writer.shutdown(std::net::Shutdown::Both);
                return Ok(word);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = writer.shutdown(std::net::Shutdown::Both);
    Ok(Word::Silence)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_chat_protocol::{
        ClientMessage, Command, Rejection, ServerMessage, read_frame, write_frame,
    };
    use std::{os::unix::net::UnixListener, time::Duration};

    /// Asks a chat that answers with `rejected`, or never.
    fn word(answer: Option<Option<Rejection>>, waits: bool) -> Word {
        let dir = tempfile::Builder::new()
            .prefix("cf")
            .tempdir_in("/tmp")
            .unwrap();
        let address = dir.path().join("chat.sock");
        let listener = UnixListener::bind(&address).unwrap();
        let chat = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let hello: Option<ClientMessage> = read_frame(&mut stream).unwrap();
            assert!(matches!(hello, Some(ClientMessage::Hello { .. })));
            let asked: Option<ClientMessage> = read_frame(&mut stream).unwrap();
            let Some(ClientMessage::Command {
                command: Command::SignCommit { ask },
                id,
            }) = asked
            else {
                panic!("not a commit");
            };
            assert_eq!(ask.subject, "feat: one");
            if let Some(rejected) = answer {
                write_frame(&mut stream, &ServerMessage::Ack { id, rejected }).unwrap();
            }
            // Until the helper is done: it closes the connection either way.
            let end = read_frame::<_, ClientMessage>(&mut stream);
            assert!(!matches!(end, Ok(Some(_))));
        });
        let ask = CommitAsk {
            subject: "feat: one".into(),
            ..CommitAsk::default()
        };
        let said = asked(&address, ask, Duration::from_millis(300), || waits).unwrap();
        chat.join().unwrap();
        said
    }

    #[test]
    fn only_the_persons_yes_signs() {
        assert_eq!(word(Some(None), true), Word::Sign);
        assert_eq!(word(Some(Some(Rejection::Denied)), true), Word::Deny);
        assert_eq!(word(Some(Some(Rejection::QueueFull)), true), Word::Busy);
        assert_eq!(
            word(Some(Some(Rejection::Unsupported)), true),
            Word::Outdated
        );
        assert_eq!(word(Some(Some(Rejection::NotReady)), true), Word::Silence);
        assert_eq!(word(None, true), Word::Silence, "nobody answered");
        assert_eq!(word(None, false), Word::Silence, "its git ended");
    }

    #[test]
    fn a_commit_is_described_by_what_is_signed() {
        let object = format!(
            "tree {0}\nauthor A <a@x.y> 1 +0000\ncommitter B <b@x.y> 2 +0000\n\nfeat: one\n\nMore\n",
            "a".repeat(40)
        );
        let signable = Signable::parse(object.as_bytes()).unwrap();
        let changes = Some("1 file changed".into());
        let ask = describe(&signable, Some("o/r".into()), None, changes);
        assert_eq!(
            ask.title(),
            "Sign this commit?\nfeat: one\n(1 more line in the message)\n1 file changed\no/r\nB <b@x.y>\nWritten by A <a@x.y>"
        );
    }
}
