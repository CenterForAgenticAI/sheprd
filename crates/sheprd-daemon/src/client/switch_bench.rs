use super::{ConnectOptions, DaemonClient, SheprdBackend};
use crate::paths::DaemonPaths;
use std::time::{Duration, Instant};

#[allow(dead_code, clippy::disallowed_methods)]
#[path = "../../../test-support/sandbox.rs"]
mod sandbox;
#[path = "../../../test-support/terminal_switch.rs"]
mod switch;

struct Daemon {
    child: Option<std::process::Child>,
    paths: DaemonPaths,
}

impl Daemon {
    fn start(sandbox: &sandbox::Sandbox) -> Self {
        let paths = DaemonPaths::from_root(sandbox.dir.join("d"));
        let child = sandbox
            .command(sandbox::daemon_binary(), "daemon.log")
            .args(["daemon", "serve", "--state-dir"])
            .arg(paths.root())
            .arg("--no-auto-continue")
            .spawn()
            .unwrap();
        Self {
            child: Some(child),
            paths,
        }
    }

    fn connect(&self) -> crate::Result<DaemonClient> {
        DaemonClient::connect_local(
            self.paths.clone(),
            ConnectOptions {
                auto_start: false,
                ..Default::default()
            },
        )
    }

    // Holders survive a lost RPC connection and even a dead coordinator.
    // Recover through the private daemon first, then check the actual
    // sockets in this benchmark's private PTY directory before deleting it.
    fn cleanup(&self) -> Result<(), Box<dyn std::error::Error>> {
        use crate::holder_protocol::{DaemonToHolder, read_hello, write_to_holder};
        use std::os::unix::{fs::FileTypeExt, net::UnixStream};
        if let Ok(client) = self.connect()
            && let Ok(state) = client.list_state()
        {
            for record in state.terminals.into_iter().filter(|r| !r.closed) {
                let _ = client.kill_terminal(&record.id);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut pending = false;
            for entry in std::fs::read_dir(self.paths.ptys_dir())? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "sock")
                    || !entry.file_type()?.is_socket()
                {
                    continue;
                }
                let mut stream = match UnixStream::connect(&path) {
                    Ok(stream) => stream,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                        ) =>
                    {
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                };
                pending = true;
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err("private holder failed to stop".into());
                }
                stream.set_read_timeout(Some(remaining))?;
                stream.set_write_timeout(Some(remaining))?;
                if let Ok(Some(hello)) = read_hello(&mut stream)
                    && self.paths.pty_socket_path(&hello.terminal_id)? == path
                {
                    let _ = write_to_holder(
                        &mut stream,
                        &DaemonToHolder::Shutdown {
                            preserve_shell: false,
                        },
                    );
                }
            }
            if !pending {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn finish(mut self) {
        self.cleanup().unwrap();
        sandbox::stop_children([&mut self.child.take()]);
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if self.child.is_some()
            && let Err(error) = self.cleanup()
        {
            eprintln!("failed to clean up private holders: {error}");
        }
        sandbox::stop_children([&mut self.child.take()]);
    }
}

#[test]
#[ignore = "requires an explicitly selected sheprd-acp and 120 private PTYs"]
fn bench_terminal_switch() {
    let sandbox = sandbox::Sandbox::new();
    let daemon = Daemon::start(&sandbox);
    let client = ready(&daemon);
    switch::run(SheprdBackend::new(client, 10_000), &sandbox.dir);
    let state = daemon.connect().unwrap().list_state().unwrap();
    assert!(state.terminals.iter().all(|record| record.closed));
    daemon.finish();
}

fn ready(daemon: &Daemon) -> DaemonClient {
    let start = Instant::now();
    loop {
        match daemon.connect() {
            Ok(client) => return client,
            Err(_) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(error) => panic!("daemon not ready: {error}"),
        }
    }
}

#[test]
#[ignore = "requires an explicitly selected sheprd-acp and private PTY"]
fn cleanup_reaches_a_holder_after_the_private_daemon_dies() {
    use sheprd_backend::{Backend, Spawn};
    let sandbox = sandbox::Sandbox::new();
    let mut daemon = Daemon::start(&sandbox);
    let backend = SheprdBackend::new(ready(&daemon), 100);
    let pane = backend
        .spawn(&Spawn {
            argv: vec!["/bin/sh".into(), "-c".into(), "read -r line".into()],
            cwd: Some(sandbox.dir.clone()),
            ..Spawn::default()
        })
        .unwrap();
    let socket = daemon.paths.pty_socket_path(&pane.id).unwrap();
    sandbox::stop_children([&mut daemon.child]);
    assert!(std::os::unix::net::UnixStream::connect(&socket).is_ok());
    drop(daemon);
    assert!(std::os::unix::net::UnixStream::connect(&socket).is_err());
}
