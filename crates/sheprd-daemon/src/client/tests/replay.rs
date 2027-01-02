use super::*;

#[test]
fn a_layout_wake_before_replay_eof_cannot_publish_a_blank_frame() {
    let dir = short_tempdir();
    let paths = DaemonPaths::from_root(dir.path().join("d"));
    let _daemon = spawn_fake_daemon(paths.clone(), Vec::new());
    let id = TerminalId::new("sheprd-wait").unwrap();
    let listener = Listener::bind(&paths.pty_socket_path(&id).unwrap()).unwrap();
    let client = DaemonClient::connect_local(
        paths,
        ConnectOptions {
            auto_start: false,
            ..Default::default()
        },
    )
    .unwrap();
    let backend = SheprdBackend::new(client, 100);
    let (send, resume) = std::sync::mpsc::channel();
    let holder_id = id.clone();
    let holder = thread::spawn(move || {
        let (mut read, mut write, _closer) = listener.accept().unwrap().split().unwrap();
        let hello = HolderHello {
            terminal_id: holder_id,
            boot_id: BootId::new("test").unwrap(),
            pid: 42,
            cols: 80,
            rows: 24,
            cwd: "/".into(),
            ring_seq: 2,
        };
        write_hello(&mut write, &hello).unwrap();
        read_from_daemon(&mut read).unwrap();
        resume.recv_timeout(Duration::from_secs(5)).unwrap();
        write_to_daemon(
            &mut write,
            &HolderToDaemon::ScrollbackChunk {
                offset: 0,
                bytes: b"ok".to_vec(),
                eof: true,
            },
        )
        .unwrap();
        let _ = resume.recv_timeout(Duration::from_secs(5));
    });
    let mut view = backend
        .attach(&id, Size::new(80, 24).unwrap(), Role::Observer)
        .unwrap();
    view.waker().unwrap()();
    assert!(view.next(Duration::ZERO).unwrap().is_empty());
    assert!(view.replay_pending());
    send.send(()).unwrap();
    let updates = view.next(Duration::from_secs(3)).unwrap();
    assert!(
        updates
            .iter()
            .any(|u| matches!(u, SurfaceUpdate::Frame(f) if f.cells[0].symbol == "o"))
    );
    assert!(!view.replay_pending());
    drop(send);
    holder.join().unwrap();
}
