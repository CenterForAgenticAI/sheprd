//! Shutting a Firecracker sandbox down through its agent.

use sheprd_machine_host::{
    Name,
    backend::firecracker::{Sandbox, vsock},
};
use sheprd_machine_protocol::{self as wire, Request as AgentRequest};
use std::{io, path::Path, time::Duration};

/// What the tools disk calls the script that shuts a guest down.
const STOP: &str = "/run/sheprd/stop";
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// Asks the guest to finish and write its disk, then ends it within `limit`
/// whether or not it did.
pub(super) fn stop(name: &Name, sandbox: Sandbox, force: bool, limit: Duration) {
    if force {
        return;
    }
    match ask_to_stop(sandbox.agent()) {
        Ok(()) => sandbox.wait_stopped(limit),
        Err(error) => {
            tracing::warn!(machine = %name, %error, "The sandbox did not take a shutdown; ending it");
        }
    }
}

fn ask_to_stop(agent: &Path) -> io::Result<()> {
    let stream = vsock::connect(agent)?;
    stream.set_read_timeout(Some(STOP_TIMEOUT))?;
    let request = AgentRequest::Exec {
        argv: vec![STOP.to_owned()],
        cwd: Some("/".to_owned()),
        timeout_ms: 2_000,
    };
    let reply = wire::exchange(&stream, &request).map_err(io::Error::other)?;
    let done: wire::Exec = wire::parse(&reply).map_err(io::Error::other)?;
    match done.status {
        Some(0) => Ok(()),
        status => Err(io::Error::other(format!("{STOP} ended with {status:?}"))),
    }
}
