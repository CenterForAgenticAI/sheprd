//! Titles given to spaces of Sheprd's own daemon.

use super::*;
use sheprd_client::private_endpoint::Listener;
use sheprd_daemon::{
    boot::BootId,
    client::ConnectOptions,
    paths::DaemonPaths,
    protocol::{
        ClientFrame, Op, REVISION, Reply, ReplyBody, ServerFrame, StateSnapshot, VERSION, Welcome,
        read_frame, write_frame,
    },
};
use std::{
    io::{BufReader, BufWriter},
    sync::Mutex,
    thread,
};

/// A daemon holding `spaces`, where the person makes the edit `meanwhile`
/// just before the next one lands.
fn serve(paths: &DaemonPaths, spaces: Arc<Mutex<Spaces>>, mut meanwhile: Option<Edit>) {
    paths.ensure_layout().unwrap();
    let listener = Listener::bind(&paths.daemon_socket_path().unwrap()).unwrap();
    thread::spawn(move || {
        let (reader, writer, _closer) = listener.accept().unwrap().split().unwrap();
        let (mut reader, mut writer) = (BufReader::new(reader), BufWriter::new(writer));
        let boot_id = BootId::new("boot-titles").unwrap();
        read_frame::<_, ClientFrame>(&mut reader).unwrap();
        let welcome = Welcome {
            version: VERSION,
            revision: REVISION,
            boot_id: boot_id.clone(),
            daemon_version: "test".into(),
            seq: 0,
        };
        write_frame(&mut writer, &ServerFrame::Welcome(welcome)).unwrap();
        while let Ok(Some(ClientFrame::Request(request))) = read_frame(&mut reader) {
            let mut held = spaces.lock().unwrap();
            let body = match request.op {
                Op::ListState => ReplyBody::State(Box::new(StateSnapshot {
                    seq: 0,
                    boot_id: boot_id.clone(),
                    spaces_version: 1,
                    spaces: held.clone(),
                    terminals: Vec::new(),
                    chats: Vec::new(),
                })),
                Op::EditSpaces { edits } => {
                    for edit in meanwhile.take().into_iter().chain(edits) {
                        held.apply(edit).unwrap();
                    }
                    ReplyBody::Spaces {
                        version: 2,
                        spaces: Box::new(held.clone()),
                    }
                }
                _ => ReplyBody::Pong,
            };
            let reply = Reply {
                id: request.id,
                seq: 0,
                result: Ok(body),
            };
            if write_frame(&mut writer, &ServerFrame::Reply(reply)).is_err() {
                return;
            }
        }
    });
}

#[test]
fn a_name_typed_while_a_title_is_on_its_way_stays() {
    let typed = Edit::RenameWorkspace {
        id: "space-a".into(),
        label: "Mine".into(),
        by: NamedBy::Person,
        over: None,
    };
    for (meanwhile, renamed, name) in [
        (None, true, ("Fix login", NamedBy::Agent)),
        (Some(typed), false, ("Mine", NamedBy::Person)),
    ] {
        let dir = tempfile::Builder::new()
            .prefix("rc")
            .tempdir_in("/tmp")
            .unwrap();
        let paths = DaemonPaths::from_root(dir.path().join("d"));
        let mut spaces = Spaces::default();
        spaces
            .apply(Edit::KeepWorkspace(called("app", NamedBy::Nobody)))
            .unwrap();
        let spaces = Arc::new(Mutex::new(spaces));
        serve(&paths, spaces.clone(), meanwhile);
        let client = DaemonClient::connect_local(
            paths,
            ConnectOptions {
                auto_start: false,
                ..ConnectOptions::default()
            },
        )
        .unwrap();
        let title = given("Fix login", None);
        assert_eq!(
            title_on_daemon(&client, "space-a", &title).unwrap(),
            renamed
        );
        let held = spaces.lock().unwrap();
        let kept = held.workspace("space-a").unwrap();
        assert_eq!((kept.label.as_str(), kept.named), name);
    }
}
