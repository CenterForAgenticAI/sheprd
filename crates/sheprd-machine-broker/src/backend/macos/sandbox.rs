//! Cold boot and shutdown of the headless guest. Its init does not run
//! systemd, so the desktop power button would leave the machine running.

use super::{MacosRuntime, VmReply, VmRequest, XPC_TIMEOUT, ensure_service_installed};
use crate::{Error, Result};
use sheprd_machine_broker_client::protocol::MachineState;
use sheprd_machine_host::{
    Name,
    backend::apple::sandbox,
    metadata::{self, BootMetadata},
    store,
};
use sheprd_machine_protocol::{self as wire, Request};
use std::{
    os::unix::net::UnixStream,
    thread,
    time::{Duration, Instant},
};

const BOOT_TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(100);
const AGENT_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn is_sandbox(name: &Name) -> Result<bool> {
    Ok(metadata::read_in(&store::folder(name)?)?.boot == BootMetadata::LinuxFirecracker)
}

impl MacosRuntime {
    pub(super) fn start_sandbox(&self, name: &Name) -> Result<MachineState> {
        let spec = sandbox::spec(name)?;
        ensure_service_installed()?;
        let (hello, _) = self.xpc_request(VmRequest::Hello, XPC_TIMEOUT)?;
        if !matches!(
            hello,
            VmReply::Hello {
                sandboxes: true,
                ..
            }
        ) {
            return Err(Error::Unsupported(
                "This VM service cannot boot sandboxes. Stop any running machines and update Sheprd VM".into(),
            ));
        }
        self.xpc_request(VmRequest::Start { spec }, XPC_TIMEOUT)?;
        // VZ reports "running" before Linux mounts the overlay. Only return
        // once an immediate exec can connect to the guest's own vsock.
        let deadline = Instant::now() + BOOT_TIMEOUT;
        loop {
            match self.connect(name, false, AGENT_TIMEOUT).and_then(probe) {
                Ok(()) => break,
                Err(error) => {
                    if !self.sandbox_live(name)? {
                        return Err(error);
                    }
                    if Instant::now() >= deadline {
                        if let Err(stop) = self.stop(name, true) {
                            tracing::warn!(machine = %name, %stop, "Cannot stop an unresponsive sandbox");
                        }
                        return Err(Error::AgentUnreachable {
                            machine: name.as_str().to_owned(),
                            reason: format!(
                                "sandbox did not answer within {} seconds: {error}",
                                BOOT_TIMEOUT.as_secs()
                            ),
                        });
                    }
                    thread::sleep(POLL);
                }
            }
        }
        self.record_state(name.as_str(), MachineState::Running);
        Ok(MachineState::Running)
    }

    pub(super) fn stop_sandbox(&self, name: &Name) -> Result<MachineState> {
        let shutdown = self
            .connect(name, false, AGENT_TIMEOUT)
            .and_then(ask_to_stop);
        match shutdown {
            Ok(()) => {
                let deadline = Instant::now() + AGENT_TIMEOUT;
                while Instant::now() < deadline {
                    if !self.sandbox_live(name)? {
                        self.record_state(name.as_str(), MachineState::Stopped);
                        return Ok(MachineState::Stopped);
                    }
                    thread::sleep(POLL);
                }
            }
            Err(error) => {
                tracing::warn!(machine = %name, %error, "The sandbox did not take a shutdown");
            }
        }
        // A guest can reset instead of exiting, or its agent can be down.
        // Wait for VZ to release the overlay before reporting it stopped.
        self.stop(name, true)
    }

    fn sandbox_live(&self, name: &Name) -> Result<bool> {
        let (reply, _) = self.xpc_request(VmRequest::Hello, AGENT_TIMEOUT)?;
        let VmReply::Hello { machines, .. } = reply else {
            return Err(Error::Internal(
                "Expected machine list from sheprd-vm".into(),
            ));
        };
        Ok(machines
            .iter()
            .any(|m| m.name == name.as_str() && m.state.is_live()))
    }
}

fn exchange(stream: UnixStream, request: &Request) -> Result<Vec<u8>> {
    stream.set_read_timeout(Some(AGENT_TIMEOUT))?;
    stream.set_write_timeout(Some(AGENT_TIMEOUT))?;
    Ok(wire::exchange(&stream, request)?)
}

fn probe(stream: UnixStream) -> Result<()> {
    let hello: wire::Hello = wire::parse(&exchange(stream, &Request::Hello)?)?;
    if !hello.effective_capabilities().exec {
        return Err(Error::Unsupported(
            "The sandbox agent cannot run commands".into(),
        ));
    }
    Ok(())
}

fn ask_to_stop(stream: UnixStream) -> Result<()> {
    let request = Request::Exec {
        argv: vec!["/run/sheprd/stop".into()],
        cwd: Some("/".into()),
        timeout_ms: 2_000,
    };
    let done: wire::Exec = wire::parse(&exchange(stream, &request)?)?;
    if done.status != Some(0) {
        return Err(Error::AgentRefused {
            message: "The sandbox shutdown script failed".into(),
        });
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn answer(body: &[u8]) -> (UnixStream, UnixStream) {
        let (host, mut guest) = UnixStream::pair().unwrap();
        guest
            .write_all(&u32::try_from(body.len()).unwrap().to_be_bytes())
            .unwrap();
        guest.write_all(body).unwrap();
        (host, guest)
    }

    #[test]
    fn readiness_requires_an_agent_that_can_exec() {
        let (host, guest) = answer(br#"{"ok":true,"version":1,"width":0,"height":0,"scale":1.0,"capabilities":{"exec":true,"screenshot":false,"keyboard":false,"pointer":false,"text":false,"desktop_ready":false}}"#);
        probe(host).unwrap();
        let asked: Request = serde_json::from_slice(&wire::read_reply(guest).unwrap()).unwrap();
        assert_eq!(asked, Request::Hello);
        let (host, _guest) = answer(br#"{"ok":false,"error":"not_ready"}"#);
        assert!(matches!(probe(host), Err(Error::AgentReply(_))));
    }

    #[test]
    fn normal_shutdown_uses_the_guest_script() {
        let (host, guest) = answer(br#"{"ok":true,"status":0,"stdout":"","stderr":"","timed_out":false,"truncated":false}"#);
        ask_to_stop(host).unwrap();
        let asked: Request = serde_json::from_slice(&wire::read_reply(guest).unwrap()).unwrap();
        assert!(matches!(asked, Request::Exec { argv, .. } if argv == ["/run/sheprd/stop"]));
    }
}
