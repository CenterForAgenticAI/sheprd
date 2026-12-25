#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use sheprd_remote_control::hooks::{Delivery, TOKEN_LEN, decode_answer, encode_delivery};
use std::{io::Read, io::Write, os::unix::fs::PermissionsExt, os::unix::net::UnixStream};

#[test]
fn a_delivery_for_no_hook_is_answered_404_and_the_socket_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    std::fs::create_dir_all(&paths.state).unwrap();
    // A socket a dead daemon left is replaced.
    std::fs::write(paths.hooks_socket(), b"stale").unwrap();
    let log = Logbook::new(paths.log());
    let stop = Arc::new(AtomicBool::new(false));
    let (fire, _fired) = std::sync::mpsc::sync_channel(QUEUE);
    let gate = Gate::new(Arc::new(Registry::default()));
    let thread = listen(&paths, &log, Arc::clone(&stop), gate, fire).unwrap();
    let mode = std::fs::metadata(paths.hooks_socket())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    let delivery = Delivery {
        token: "t".repeat(TOKEN_LEN),
        headers: vec![("x-github-event".into(), "ping".into())],
        query: None,
        sender: None,
        received_at: 0,
    };
    let mut stream = UnixStream::connect(paths.hooks_socket()).unwrap();
    stream
        .write_all(&encode_delivery(&delivery, b"{}").unwrap())
        .unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    assert_eq!(decode_answer(&reply[4..]).unwrap().status, 404);

    // Junk gets no answer, and the listener keeps going.
    let mut junk = UnixStream::connect(paths.hooks_socket()).unwrap();
    junk.write_all(&[0xff; 8]).unwrap();
    let mut nothing = Vec::new();
    // Closed, possibly reset with the junk unread: either way, no answer.
    let _ = junk.read_to_end(&mut nothing);
    assert!(nothing.is_empty());
    let mut again = UnixStream::connect(paths.hooks_socket()).unwrap();
    again
        .write_all(&encode_delivery(&delivery, b"{}").unwrap())
        .unwrap();
    let mut reply = Vec::new();
    again.read_to_end(&mut reply).unwrap();
    assert_eq!(decode_answer(&reply[4..]).unwrap().status, 404);

    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap();
    assert!(!paths.hooks_socket().exists());
}
