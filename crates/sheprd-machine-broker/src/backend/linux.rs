//! Linux runtime adapter backed by `sheprd-machine-host`: desktop machines in
//! QEMU/KVM, and sandboxes in Firecracker.

mod network;
mod sandbox;

use crate::{Error, Result};
use sheprd_machine_broker_client::protocol::{MAX_EXEC_TIMEOUT_MS, MachineState};
use sheprd_machine_host::{
    Name,
    backend::{
        firecracker::{Sandbox, vsock},
        kvm::{
            HostCapabilities, args, custom,
            process::{QemuProcess, prepare_runtime},
            qmp::QmpClient,
        },
    },
    configuration,
    metadata::{self, AgentTransport, BootMetadata},
    store,
};
use sheprd_machine_protocol::{self as wire, Request as AgentRequest};
use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const AGENT_SLACK: Duration = Duration::from_secs(20);
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const GRACEFUL_STOP_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_POLL: Duration = Duration::from_millis(100);

#[derive(Clone)]
enum ResolvedTransport {
    None,
    VirtioSerial(PathBuf),
    Tcp {
        host_port: u16,
        auth_token: String,
    },
    Vsock,
    /// Firecracker's socket in front of the guest's vsock.
    Sandbox(PathBuf),
}

struct RunningQemu {
    process: QemuProcess,
    qmp: QmpClient,
    transport: ResolvedTransport,
}

enum Running {
    Qemu(RunningQemu),
    Sandbox(network::Network, Sandbox),
}

impl Running {
    fn is_live(&self) -> bool {
        match self {
            Self::Qemu(vm) => vm.process.try_exit_status().is_none(),
            Self::Sandbox(_, sandbox) => sandbox.is_running(),
        }
    }

    fn transport(&self) -> ResolvedTransport {
        match self {
            Self::Qemu(vm) => vm.transport.clone(),
            Self::Sandbox(_, sandbox) => ResolvedTransport::Sandbox(sandbox.agent().clone()),
        }
    }
}

pub(super) struct LinuxRuntime {
    running: Arc<Mutex<HashMap<String, Running>>>,
}

impl LinuxRuntime {
    pub(super) fn new() -> Self {
        Self {
            running: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(super) fn states(&self) -> HashMap<String, MachineState> {
        let mut guard = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.retain(|_, vm| vm.is_live());
        guard
            .keys()
            .map(|name| (name.clone(), MachineState::Running))
            .collect()
    }

    pub(super) fn live_count(&self) -> u32 {
        u32::try_from(self.states().len()).unwrap_or(u32::MAX)
    }

    pub(super) fn start(&self, name: &Name) -> Result<MachineState> {
        if self.states().contains_key(name.as_str()) {
            return Ok(MachineState::Running);
        }
        let folder = store::folder(name)?;
        if metadata::read_in(&folder)?.boot == BootMetadata::LinuxFirecracker {
            let sandbox = Sandbox::start(name)?;
            let network = network::Network::start(name, sandbox.agent())?;
            self.running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(name.as_str().to_owned(), Running::Sandbox(network, sandbox));
            return Ok(MachineState::Running);
        }
        let bundle = configuration::Bundle::read(name)?;
        let host = HostCapabilities::probe();
        let runtime = prepare_runtime(name, &folder)?;
        let custom = custom::read_in(&folder).ok();
        let spec = args::build(&folder, &bundle, &host, &runtime, custom.as_ref())?;
        let process = QemuProcess::spawn(&spec, host.swtpm.as_deref(), &runtime)?;
        let running = Arc::clone(&self.running);
        let machine_name = name.as_str().to_owned();
        let qmp = QmpClient::connect(runtime.qmp_sock.clone(), move |_| {
            if let Some(Running::Qemu(vm)) = running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&machine_name)
            {
                vm.process.wait_stopped();
            }
        })?;
        let transport = match spec.agent_transport {
            AgentTransport::None => ResolvedTransport::None,
            AgentTransport::VirtioSerial => {
                ResolvedTransport::VirtioSerial(runtime.agent_sock.clone())
            }
            AgentTransport::Tcp {
                guest_port,
                auth_token,
            } => {
                let target_port = spec.tcp_agent_guest_port.unwrap_or(guest_port);
                let host_port = qmp.query_hostfwd_port(target_port)?;
                ResolvedTransport::Tcp {
                    host_port,
                    auth_token,
                }
            }
            AgentTransport::Vsock => ResolvedTransport::Vsock,
        };
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                name.as_str().to_owned(),
                Running::Qemu(RunningQemu {
                    process,
                    qmp,
                    transport,
                }),
            );
        Ok(MachineState::Running)
    }

    pub(super) fn suspend(&self, name: &Name) -> Result<MachineState> {
        Err(Error::Unsupported(format!(
            "suspend is not supported on Linux KVM for {}",
            name.as_str()
        )))
    }

    pub(super) fn stop(&self, name: &Name, force: bool) -> Result<MachineState> {
        let vm = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(name.as_str());
        let vm = match vm {
            None => return Ok(MachineState::Stopped),
            Some(Running::Sandbox(network, sandbox)) => {
                drop(network);
                sandbox::stop(name, sandbox, force, GRACEFUL_STOP_TIMEOUT);
                return Ok(MachineState::Stopped);
            }
            Some(Running::Qemu(vm)) => vm,
        };
        if force {
            let _ = vm.qmp.quit();
            vm.process.force_stop();
            return Ok(MachineState::Stopped);
        }

        if vm.qmp.system_powerdown().is_err() {
            vm.process.force_stop();
            return Ok(MachineState::Stopped);
        }

        // Keep `RunningQemu` alive until the guest shuts down cleanly instead of
        // dropping `QemuProcess` immediately (whose Drop calls `force_stop()`).
        let deadline = Instant::now() + GRACEFUL_STOP_TIMEOUT;
        while Instant::now() < deadline {
            if vm.process.try_exit_status().is_some() || vm.qmp.is_closed() {
                break;
            }
            thread::sleep(STOP_POLL);
        }
        vm.process.wait_stopped();
        Ok(MachineState::Stopped)
    }

    pub(super) fn agent_request(
        &self,
        name: &Name,
        request: &AgentRequest,
    ) -> Result<serde_json::Value> {
        let transport = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name.as_str())
            .map(Running::transport)
            .ok_or_else(|| Error::MachineNotRunning(name.as_str().to_owned()))?;
        let extra = match request {
            AgentRequest::Exec { timeout_ms, .. } => {
                Duration::from_millis((*timeout_ms).min(MAX_EXEC_TIMEOUT_MS))
            }
            other => other.posting_time(),
        };
        let limit = extra + AGENT_SLACK;
        let bytes = match transport {
            ResolvedTransport::VirtioSerial(agent_sock) => {
                let stream =
                    UnixStream::connect(&agent_sock).map_err(|error| unreachable(name, error))?;
                exchange(name, &stream, request, limit)?
            }
            ResolvedTransport::Sandbox(agent_sock) => {
                let stream =
                    vsock::connect(&agent_sock).map_err(|error| unreachable(name, error))?;
                exchange(name, &stream, request, limit)?
            }
            ResolvedTransport::Tcp {
                host_port,
                auth_token,
            } => {
                let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, host_port);
                let stream = TcpStream::connect_timeout(&addr.into(), TCP_CONNECT_TIMEOUT)
                    .map_err(|error| unreachable(name, error))?;
                stream.set_read_timeout(Some(limit))?;
                stream.set_write_timeout(Some(AGENT_SLACK))?;
                wire::exchange_with_auth(&stream, request, Some(&auth_token))
                    .map_err(|error| unreachable(name, error))?
            }
            ResolvedTransport::None => {
                return Err(Error::Unsupported(format!(
                    "machine {} has no guest agent transport configured",
                    name.as_str()
                )));
            }
            ResolvedTransport::Vsock => {
                return Err(Error::Unsupported(format!(
                    "vsock guest agent transport is not supported by Linux broker backend for {}",
                    name.as_str()
                )));
            }
        };
        serde_json::from_slice(&bytes).map_err(|error| Error::AgentRefused {
            message: format!("invalid agent JSON reply: {error}"),
        })
    }
}

fn exchange(
    name: &Name,
    stream: &UnixStream,
    request: &AgentRequest,
    limit: Duration,
) -> Result<Vec<u8>> {
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(AGENT_SLACK))?;
    wire::exchange(stream, request).map_err(|error| unreachable(name, error))
}

fn unreachable(name: &Name, error: impl std::fmt::Display) -> Error {
    Error::AgentUnreachable {
        machine: name.as_str().to_owned(),
        reason: error.to_string(),
    }
}
