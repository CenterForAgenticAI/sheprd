//! A space closed from the phone is told to the chats on this computer.

use super::*;
use crate::hub::{ChatRow, Workspace};
use sheprd_chat_protocol::{
    ClientMessage, Command, Cursor, EndpointId, ServerMessage, Transcript, VERSION, read_frame,
    write_frame,
};
use sheprd_client::protocol::AgentStatus;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

/// A folder left, the folders of the other spaces, and the space's ID.
type Left = (PathBuf, Vec<PathBuf>, Option<String>);

/// A chat program that passes on the spaces it hears were left.
fn serve_chat(listener: UnixListener) -> mpsc::Receiver<Left> {
    let (told, folders) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let _: Option<ClientMessage> = read_frame(&mut reader).unwrap();
        let welcome = ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: Some("p1".into()),
            version: VERSION,
        };
        let snapshot = ServerMessage::Snapshot {
            cursor: Cursor {
                epoch: uuid::Uuid::new_v4(),
                seq: 0,
            },
            transcript: Box::new(Transcript::new("Claude")),
        };
        write_frame(&mut stream, &welcome).unwrap();
        write_frame(&mut stream, &snapshot).unwrap();
        while let Ok(Some(message)) = read_frame::<_, ClientMessage>(&mut reader) {
            if let ClientMessage::Command {
                command:
                    Command::SpaceLeft {
                        folder,
                        open,
                        space,
                    },
                ..
            } = message
            {
                let _ = told.send((folder, open, space));
            }
        }
    });
    folders
}

/// A Herdr that answers its calls with `answers`, in order.
fn serve_herdr(listener: UnixListener, answers: [&'static str; 2]) {
    std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            writeln!(stream, "{answer}").unwrap();
        }
    });
}

fn workspace(id: &str, cwd: &str, chats: Vec<ChatRow>) -> Workspace {
    Workspace {
        id: id.into(),
        label: id.into(),
        branch: None,
        cwd: cwd.into(),
        worktree: None,
        session: None,
        chats,
        terminals: Vec::new(),
    }
}

#[tokio::test]
async fn chats_hear_of_a_space_the_phone_closed_and_not_of_a_refused_one() {
    let dir = tempfile::tempdir().unwrap();
    let endpoint = EndpointId::random();
    let folders = serve_chat(
        UnixListener::bind(sheprd_chat_protocol::endpoint_path(dir.path(), &endpoint)).unwrap(),
    );
    serve_herdr(
        UnixListener::bind(dir.path().join("h.sock")).unwrap(),
        [
            r#"{"id":"remote","error":{"code":"busy","message":"busy"}}"#,
            r#"{"id":"remote","result":{}}"#,
        ],
    );
    let chat = ChatRow {
        pane: "p1".into(),
        tab: "t1".into(),
        endpoint,
        agent: Some("claude".into()),
        title: "Chat".into(),
        named: true,
        status: AgentStatus::Idle,
    };
    let layout = Layout {
        connected: true,
        boot: "b".into(),
        working: 0,
        waiting: 0,
        in_wsl: (0, 0),
        workspaces: vec![
            workspace("w1", "/code/app", vec![chat]),
            workspace("w2", "/code/refused", Vec::new()),
            workspace("w3", "/code/closed", Vec::new()),
        ],
        ..Layout::default()
    };
    let hub = Hub::offline_with_chats_and_api(
        layout,
        dir.path().to_path_buf(),
        dir.path().join("h-client.sock"),
    );
    let state = state_with(dir.path(), hub);
    let connected = async {
        while (state.hub.chat("p1")).is_none_or(|chat| chat.connected_cursor().is_none()) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), connected)
        .await
        .unwrap();

    let (_, token) = signed_in(&state, 7);
    let close = |workspace: &str| {
        let path = format!("/api/v2/workspaces/{workspace}/close");
        terminal::authorized(post(&path, json!({})), &token)
    };
    assert_ne!(send(&state, close("w2")).await.0, StatusCode::OK);
    let (status, _, body) = send(&state, close("w3")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let told = tokio::task::spawn_blocking(move || folders.recv_timeout(Duration::from_secs(5)));
    let (folder, open, space) = told.await.unwrap().unwrap();
    assert_eq!(folder, Path::new("/code/closed"));
    assert_eq!(open, [Path::new("/code/app"), Path::new("/code/refused")]);
    assert_eq!(space.as_deref(), Some("w3"));
}
