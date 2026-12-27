//! The chat's program hears of a share while it runs, over a real private
//! endpoint.
#![cfg(unix)]

use super::super::announce::Source;
use crate::hub::Chat;
use sheprd_chat_protocol::{
    ClientMessage, Command, Cursor, ServerMessage, Transcript, read_frame, write_frame,
};
use sheprd_client::private_endpoint::Listener;
use std::{
    io::{BufReader, BufWriter, Write},
    time::Duration,
};
use tokio::sync::{broadcast, mpsc, oneshot};
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_program_is_told_on_each_connection_and_when_the_share_ends() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chat.sock");
    let listener = Listener::bind(&path).unwrap();
    let (heard, mut hears) = mpsc::unbounded_channel();
    // Drops the first connection after one command, then keeps the second.
    std::thread::spawn(move || {
        for commands in [1, 2] {
            let (reader, writer, closer) = listener.accept().unwrap().split().unwrap();
            let (mut reader, mut writer) = (BufReader::new(reader), BufWriter::new(writer));
            let _hello = read_frame::<_, ClientMessage>(&mut reader).unwrap();
            let mut send = |message: &ServerMessage| {
                write_frame(&mut writer, message).unwrap();
                writer.flush().unwrap();
            };
            send(&ServerMessage::Welcome {
                agent: "Claude".into(),
                pane: None,
                version: sheprd_chat_protocol::VERSION,
            });
            send(&ServerMessage::Snapshot {
                cursor: Cursor::new_epoch(),
                transcript: Box::new(Transcript::new("Claude")),
            });
            for _ in 0..commands {
                let Some(ClientMessage::Command { command, id }) =
                    read_frame::<_, ClientMessage>(&mut reader).unwrap()
                else {
                    panic!("expected a command");
                };
                send(&ServerMessage::Ack { id, rejected: None });
                heard.send(command).unwrap();
            }
            closer.close();
        }
    });

    let chat = Chat::start("p1".into(), path, broadcast::channel(64).0).unwrap();
    let share = Uuid::new_v4();
    let (route, ended) = oneshot::channel();
    let source = Source {
        chat: chat.clone(),
        remote: true,
    };
    let announcer = tokio::spawn(source.announce(share, true, ended));
    let mut next = async || {
        tokio::time::timeout(Duration::from_secs(10), hears.recv())
            .await
            .unwrap()
            .unwrap()
    };
    let shared = |on| Command::SetShared {
        share,
        on,
        tools: true,
    };
    assert_eq!(next().await, shared(true));
    assert_eq!(next().await, shared(true));
    assert!(!chat.is_closed());
    drop(route);
    assert_eq!(next().await, shared(false));
    announcer.await.unwrap();
    assert!(chat.is_closed());
}
