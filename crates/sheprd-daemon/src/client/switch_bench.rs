use super::{ConnectOptions, DaemonClient, SheprdBackend};
use crate::paths::DaemonPaths;
use std::time::{Duration, Instant};

#[allow(dead_code, clippy::disallowed_methods)]
#[path = "../../../test-support/sandbox.rs"]
mod sandbox;
#[path = "../../../test-support/terminal_switch.rs"]
mod switch;

struct Daemon(Option<std::process::Child>);

impl Drop for Daemon {
    fn drop(&mut self) {
        sandbox::stop_children([&mut self.0]);
    }
}

#[test]
#[ignore = "requires an explicitly selected sheprd-acp and 120 private PTYs"]
fn bench_terminal_switch() {
    let sandbox = sandbox::Sandbox::new();
    let paths = DaemonPaths::from_root(sandbox.dir.join("d"));
    let _daemon = Daemon(Some(
        sandbox
            .command(sandbox::daemon_binary(), "daemon.log")
            .args(["daemon", "serve", "--state-dir"])
            .arg(paths.root())
            .arg("--no-auto-continue")
            .spawn()
            .unwrap(),
    ));
    let start = Instant::now();
    let client = loop {
        match DaemonClient::connect_local(
            paths.clone(),
            ConnectOptions {
                auto_start: false,
                ..Default::default()
            },
        ) {
            Ok(client) => break client,
            Err(_) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(error) => panic!("daemon not ready: {error}"),
        }
    };
    switch::run(SheprdBackend::new(client, 10_000), &sandbox.dir);
}
