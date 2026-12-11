//! Why a relay session ended reaches the daemon's log at info.

/// What `run` logs on this thread while it runs.
fn logged(run: impl FnOnce()) -> String {
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(move || writer.clone())
        .finish();
    // A second live dispatcher keeps a parallel test without a subscriber
    // from caching "never" for this callsite.
    let _other = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let _default = tracing::subscriber::set_default(subscriber);
    run();
    String::from_utf8(log.0.lock().unwrap().clone()).unwrap()
}

#[test]
fn an_ssh_server_turned_off_is_logged_at_info_with_its_cause() {
    let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
    let log = logged(|| crate::relay::serve::ended(&crate::relay::Error::SshServer(refused)));
    assert!(log.contains(" INFO "), "{log}");
    assert!(log.contains("a relay session ended"), "{log}");
    assert!(
        log.contains("the SSH server on this computer did not answer"),
        "{log}"
    );
    assert!(log.contains("refused"), "{log}");
}
