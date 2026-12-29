//! Linux runtime adapter backed by `sheprd-machine-host`: desktop machines in
//! QEMU/KVM, and sandboxes in Firecracker.

mod network;
mod sandbox;
#[cfg(test)]
mod tests;

use crate::{Error, Result, backend::serial::Serial, guest_io::AGENT_SLACK};
use sheprd_machine_broker_client::protocol::{MachineState, ProjectShare};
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

const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const GRACEFUL_STOP_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_POLL: Duration = Duration::from_millis(100);

#[derive(Clone)]
enum ResolvedTransport {
    None,
    VirtioSerial(Arc<Serial>),
    Tcp {
        host_port: u16,
        auth_token: String,
    },
    Vsock,
    /// Firecracker's socket in front of the guest's vsock.
    Sandbox(PathBuf),
}

struct RunningQemu {
    /// A delayed QMP callback must only finish the boot it belongs to.
    boot: Arc<()>,
    offline: bool,
    process: QemuProcess,
    qmp: QmpClient,
    transport: ResolvedTransport,
}

enum Running {
    Qemu(RunningQemu),
    Sandbox(network::Network, Sandbox),
    /// The shutdown worker owns the process. Keep its resources reserved
    /// until that worker has reaped it, without holding the registry lock.
    Stopping,
}

impl Running {
    fn is_live(&self) -> bool {
        match self {
            Self::Qemu(vm) => vm.process.try_exit_status().is_none(),
            Self::Sandbox(_, sandbox) => sandbox.is_running(),
            Self::Stopping => true,
        }
    }

    fn transport(&self, offline: bool) -> Option<ResolvedTransport> {
        match self {
            Self::Qemu(vm) if vm.offline == offline => Some(vm.transport.clone()),
            Self::Sandbox(_, sandbox) if !offline => {
                Some(ResolvedTransport::Sandbox(sandbox.agent().clone()))
            }
            _ => None,
        }
    }
}

enum Shutdown {
    Requested { force: bool },
    Qmp(Arc<()>),
}

#[derive(Clone)]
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

    pub(super) fn start(
        &self,
        name: &Name,
        offline: bool,
        project: Option<ProjectShare>,
    ) -> Result<MachineState> {
        if project.is_some() {
            return Err(Error::Unsupported(
                "project sharing requires Apple silicon".into(),
            ));
        }
        if self.states().contains_key(name.as_str()) {
            if offline {
                return Err(Error::MachineRunning(name.as_str().into()));
            }
            return Ok(MachineState::Running);
        }
        let folder = store::folder(name)?;
        if metadata::read_in(&folder)?.boot == BootMetadata::LinuxFirecracker {
            if offline {
                return Err(Error::Unsupported(
                    "offline leases require a Linux desktop image".into(),
                ));
            }
            let sandbox = Sandbox::start(name)?;
            let network = network::Network::start(name, sandbox.agent())?;
            self.running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(name.as_str().to_owned(), Running::Sandbox(network, sandbox));
            return Ok(MachineState::Running);
        }
        let bundle = if offline {
            configuration::Bundle::read_offline(name)?
        } else {
            configuration::Bundle::read(name)?
        };
        let host = HostCapabilities::probe();
        let runtime = prepare_runtime(name, &folder)?;
        let custom = custom::read_in(&folder).ok();
        let spec = args::build(&folder, &bundle, &host, &runtime, custom.as_ref())?;
        let process = QemuProcess::spawn(&spec, host.swtpm.as_deref(), &runtime)?;
        let running = self.clone();
        let machine = name.clone();
        let boot = Arc::new(());
        let callback_boot = Arc::clone(&boot);
        let qmp = QmpClient::connect(runtime.qmp_sock.clone(), move |_| {
            let _ = running.shutdown(&machine, Shutdown::Qmp(callback_boot));
        })?;
        let transport = match spec.agent_transport {
            AgentTransport::None => ResolvedTransport::None,
            AgentTransport::VirtioSerial => {
                ResolvedTransport::VirtioSerial(Arc::new(Serial::new(runtime.agent_sock)))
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
                    boot,
                    offline,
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
        self.shutdown(name, Shutdown::Requested { force })
    }

    fn shutdown(&self, name: &Name, reason: Shutdown) -> Result<MachineState> {
        let vm = {
            let mut running = self
                .running
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(slot) = running.get_mut(name.as_str()) else {
                return Ok(MachineState::Stopped);
            };
            if let Shutdown::Qmp(boot) = &reason
                && !matches!(slot, Running::Qemu(vm) if Arc::ptr_eq(boot, &vm.boot))
            {
                return Ok(MachineState::Stopped);
            }
            if matches!(slot, Running::Stopping) {
                return Err(Error::Busy(format!("{name} is shutting down")));
            }
            std::mem::replace(slot, Running::Stopping)
        };
        match (vm, reason) {
            (Running::Sandbox(network, sandbox), Shutdown::Requested { force }) => {
                drop(network);
                sandbox::stop(name, sandbox, force, GRACEFUL_STOP_TIMEOUT);
            }
            (Running::Qemu(vm), Shutdown::Requested { force }) => vm.stop(force),
            (Running::Qemu(vm), Shutdown::Qmp(_)) => vm.process.wait_stopped(),
            _ => unreachable!("only a live VM can start shutdown"),
        }
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(name.as_str());
        Ok(MachineState::Stopped)
    }

    fn transport(&self, name: &Name, offline: bool) -> Result<ResolvedTransport> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name.as_str())
            .and_then(|vm| vm.transport(offline))
            .ok_or_else(|| Error::MachineNotRunning(name.as_str().to_owned()))
    }

    pub(super) fn with_offline_socket(
        &self,
        name: &Name,
        exchange: &dyn Fn(UnixStream) -> Result<serde_json::Value>,
    ) -> Result<serde_json::Value> {
        let ResolvedTransport::VirtioSerial(serial) = self.transport(name, true)? else {
            return Err(Error::Unsupported(
                "offline KVM requires virtio serial".into(),
            ));
        };
        self.serial_exchange(name, &serial, true, exchange)
    }

    fn serial_exchange(
        &self,
        name: &Name,
        serial: &Arc<Serial>,
        offline: bool,
        exchange: impl FnOnce(UnixStream) -> Result<serde_json::Value>,
    ) -> Result<serde_json::Value> {
        serial.exchange(name, |socket| {
            // A cold boot can reuse the socket path while we connect.
            let current = self.transport(name, offline)?;
            if !matches!(current, ResolvedTransport::VirtioSerial(vm) if Arc::ptr_eq(&vm, serial)) {
                return Err(Error::MachineNotRunning(name.as_str().to_owned()));
            }
            exchange(socket)
        })
    }

    pub(super) fn agent_request(
        &self,
        name: &Name,
        request: &AgentRequest,
    ) -> Result<serde_json::Value> {
        let bytes = match self.transport(name, false)? {
            ResolvedTransport::VirtioSerial(serial) => {
                return self.serial_exchange(name, &serial, false, |socket| {
                    crate::guest_io::request(name, socket, request)
                });
            }
            ResolvedTransport::Sandbox(agent_sock) => {
                let stream =
                    vsock::connect(&agent_sock).map_err(|error| unreachable(name, error))?;
                return crate::guest_io::request(name, stream, request);
            }
            ResolvedTransport::Tcp {
                host_port,
                auth_token,
            } => {
                let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, host_port);
                let stream = TcpStream::connect_timeout(&addr.into(), TCP_CONNECT_TIMEOUT)
                    .map_err(|error| unreachable(name, error))?;
                stream.set_read_timeout(Some(crate::guest_io::allowance(request) + AGENT_SLACK))?;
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

impl RunningQemu {
    fn stop(self, force: bool) {
        if force {
            let _ = self.qmp.quit();
            self.process.force_stop();
            return;
        }

        if self.qmp.system_powerdown().is_err() {
            self.process.force_stop();
            return;
        }

        // Keep `RunningQemu` alive until the guest shuts down cleanly instead of
        // dropping `QemuProcess` immediately (whose Drop calls `force_stop()`).
        let deadline = Instant::now() + GRACEFUL_STOP_TIMEOUT;
        while Instant::now() < deadline {
            if self.process.try_exit_status().is_some() || self.qmp.is_closed() {
                break;
            }
            thread::sleep(STOP_POLL);
        }
        self.process.wait_stopped();
    }
}

fn unreachable(name: &Name, error: impl std::fmt::Display) -> Error {
    Error::AgentUnreachable {
        machine: name.as_str().to_owned(),
        reason: error.to_string(),
    }
}
