//! Linux QEMU/KVM runtime adapter backed by `sheprd-machine-host`.

use crate::{Error, Result, backend::serial::Serial, guest_io::AGENT_SLACK};
use sheprd_machine_broker_client::protocol::{MachineState, ProjectShare};
use sheprd_machine_host::{
    Name,
    backend::kvm::{
        HostCapabilities, args, custom,
        process::{QemuProcess, prepare_runtime},
        qmp::QmpClient,
    },
    configuration,
    metadata::AgentTransport,
    store,
};
use sheprd_machine_protocol::{self as wire, Request as AgentRequest};
use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    os::unix::net::UnixStream,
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
    Tcp { host_port: u16, auth_token: String },
    Vsock,
}

struct RunningQemu {
    offline: bool,
    process: QemuProcess,
    qmp: QmpClient,
    transport: ResolvedTransport,
}

pub(super) struct LinuxRuntime {
    running: Arc<Mutex<HashMap<String, RunningQemu>>>,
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
        guard.retain(|_, vm| vm.process.try_exit_status().is_none());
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
        let running = Arc::clone(&self.running);
        let machine_name = name.as_str().to_owned();
        let qmp = QmpClient::connect(runtime.qmp_sock.clone(), move |_| {
            if let Some(vm) = running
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
                RunningQemu {
                    offline,
                    process,
                    qmp,
                    transport,
                },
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
        let Some(vm) = vm else {
            return Ok(MachineState::Stopped);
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

    fn transport(&self, name: &Name, offline: bool) -> Result<ResolvedTransport> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name.as_str())
            .filter(|vm| vm.offline == offline)
            .map(|vm| vm.transport.clone())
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
            ResolvedTransport::Tcp {
                host_port,
                auth_token,
            } => {
                let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, host_port);
                let stream = TcpStream::connect_timeout(&addr.into(), TCP_CONNECT_TIMEOUT)
                    .map_err(|error| Error::AgentUnreachable {
                        machine: name.as_str().to_owned(),
                        reason: error.to_string(),
                    })?;
                stream.set_read_timeout(Some(crate::guest_io::allowance(request) + AGENT_SLACK))?;
                stream.set_write_timeout(Some(AGENT_SLACK))?;
                wire::exchange_with_auth(&stream, request, Some(&auth_token)).map_err(|error| {
                    Error::AgentUnreachable {
                        machine: name.as_str().to_owned(),
                        reason: error.to_string(),
                    }
                })?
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
