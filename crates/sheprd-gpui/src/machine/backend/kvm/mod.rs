//! Linux QEMU/KVM host backend for Linux desktop, Windows 11, and Custom QEMU
//! virtual machines.
//!
//! Spawns one QEMU child process per running VM with QMP control (`qmp.sock`),
//! local RFB display (`display.sock`), and serialized virtio-serial or
//! token-authenticated TCP guest-agent transport (`agent.sock`), requiring no
//! root privileges or `libvirtd`.

pub(crate) mod args;
pub(crate) mod custom;
pub(crate) mod probe;
pub(crate) mod process;
pub(crate) mod qmp;
pub(crate) mod rfb;
pub(crate) mod swtpm;

use super::StopReason;
use crate::machine::{
    Error, Name, Result, agent,
    configuration::Bundle,
    metadata::{AgentTransport, BootMetadata},
    store, vm,
};
use gpui::{App, AsyncApp, Task};
use std::{
    net::TcpStream,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

pub(crate) use probe::HostCapabilities;
pub(crate) use rfb::{RfbInput, RfbSession};

/// One live Linux KVM virtual machine handle.
#[derive(Clone)]
pub(crate) struct KvmVm {
    name: Name,
    folder: std::path::PathBuf,
    spec: args::LaunchSpec,
    runtime: args::RuntimePaths,
    swtpm_bin: Option<std::path::PathBuf>,
    state: Arc<Mutex<RunningState>>,
    /// Serializes virtio-serial connect + exchange + close so concurrent
    /// callers never deadlock waiting on QEMU's single-client socket.
    agent_lock: Arc<Mutex<()>>,
}

#[derive(Default)]
struct RunningState {
    process: Option<process::QemuProcess>,
    qmp: Option<qmp::QmpClient>,
    rfb: Option<RfbSession>,
    stopping_intentionally: bool,
}

impl KvmVm {
    /// Validates host capabilities and constructs a stopped `KvmVm` ready to boot.
    pub(in crate::machine) fn create(name: Name, bundle: &Bundle) -> Result<Self> {
        let folder = store::folder(&name)?;
        let host = HostCapabilities::probe();
        let custom = match &bundle.guest.boot {
            BootMetadata::LinuxKvm {
                profile: crate::machine::metadata::KvmProfile::Custom,
                ..
            } => Some(custom::read_in(&folder)?),
            _ => None,
        };
        let needs_tcp = matches!(
            custom
                .as_ref()
                .map(|c| &c.agent)
                .or_else(|| match &bundle.guest.boot {
                    BootMetadata::LinuxKvm {
                        agent_transport, ..
                    } => Some(agent_transport),
                    _ => None,
                }),
            Some(AgentTransport::Tcp { .. })
        );
        let runtime = process::prepare_runtime(&name, &folder, needs_tcp)?;
        let spec = args::build(&folder, bundle, &host, &runtime, custom.as_ref())?;
        Ok(Self {
            name,
            folder,
            spec,
            runtime,
            swtpm_bin: host.swtpm,
            state: Arc::new(Mutex::new(RunningState::default())),
            agent_lock: Arc::new(Mutex::new(())),
        })
    }

    /// Starts QEMU, connects QMP and local RFB off the UI thread, and invokes `done`.
    pub(crate) fn start(
        &self,
        app: AsyncApp,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        let vm = self.clone();
        let name = self.name.clone();
        let state = self.state.clone();
        let (stop_tx, stop_rx) = mpsc::sync_channel::<StopReason>(1);
        let (frame_tx, frame_rx) = mpsc::sync_channel::<()>(1);

        // Bridge background QMP stop and RFB frame signals onto GPUI's main thread
        // without depending on optional feature-gated channel crates.
        let stop_wait = app
            .background_executor()
            .spawn(async move { stop_rx.recv().ok() });
        app.spawn(async move |cx: &mut AsyncApp| {
            if let Some(reason) = stop_wait.await {
                let _ = cx.update(|_| vm::on_backend_stopped(name, reason));
            }
        })
        .detach();

        let frame_bg = app.background_executor().clone();
        let frame_rx = Arc::new(Mutex::new(frame_rx));
        app.spawn(async move |cx: &mut AsyncApp| {
            loop {
                let rx = frame_rx.clone();
                let next = frame_bg
                    .spawn(async move { rx.lock().ok().and_then(|guard| guard.recv().ok()) })
                    .await;
                if next.is_none() {
                    break;
                }
                let _ = cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();

        let task = app.background_executor().spawn(async move {
            let proc = process::QemuProcess::spawn(&vm.spec, vm.swtpm_bin.as_deref(), &vm.runtime)
                .map_err(|e| e.to_string())?;

            let stop_state = state.clone();
            let qmp = qmp::QmpClient::connect(vm.runtime.qmp_sock.clone(), move |failure| {
                let intentional = stop_state
                    .lock()
                    .map(|guard| guard.stopping_intentionally)
                    .unwrap_or(false);
                if let Ok(mut guard) = stop_state.lock() {
                    if let Some(rfb) = guard.rfb.take() {
                        rfb.close();
                    }
                    if let Some(proc) = guard.process.take() {
                        proc.wait_stopped();
                    }
                    guard.qmp = None;
                }
                if intentional {
                    return;
                }
                let reason = match failure {
                    None => StopReason::GuestStopped,
                    Some(msg) => StopReason::Failed(msg),
                };
                let _ = stop_tx.try_send(reason);
            });

            let qmp = match qmp {
                Ok(client) => client,
                Err(error) => {
                    let detail = proc.try_exit_status().unwrap_or_else(|| error.to_string());
                    proc.force_stop();
                    return Err(detail);
                }
            };

            let rfb = RfbSession::start(vm.runtime.display_sock.clone(), move || {
                let _ = frame_tx.try_send(());
            })
            .map_err(|e| e.to_string())?;

            if let Ok(mut guard) = state.lock() {
                guard.process = Some(proc);
                guard.qmp = Some(qmp);
                guard.rfb = Some(rfb);
            }
            Ok(())
        });

        app.spawn(async move |cx: &mut AsyncApp| {
            let result = task.await;
            let _ = cx.update(|cx| done(result.err(), cx));
        })
        .detach();
    }

    /// Sends ACPI `system_powerdown` via QMP so the guest shuts down cleanly.
    pub(crate) fn request_stop(&self) -> Result<()> {
        let qmp = self
            .state
            .lock()
            .ok()
            .and_then(|guard| guard.qmp.clone())
            .ok_or_else(|| Error::Framework("VM is not running".to_owned()))?;
        qmp.system_powerdown()
    }

    /// Synchronously force-stops QEMU and `swtpm`, used by app-quit cleanup
    /// after the graceful ACPI budget expires so no guest can outlive Sheprd.
    pub(crate) fn force_stop_sync(&self) {
        let (qmp, rfb, proc) = match self.state.lock() {
            Ok(mut guard) => {
                guard.stopping_intentionally = true;
                (guard.qmp.take(), guard.rfb.take(), guard.process.take())
            }
            Err(_) => return,
        };
        if let Some(rfb) = rfb {
            rfb.close();
        }
        if let Some(qmp) = qmp {
            let _ = qmp.quit();
        }
        if let Some(proc) = proc {
            proc.force_stop();
        }
    }

    /// Forcefully stops QEMU and reaps its child process off the UI thread.
    pub(crate) fn stop(
        &self,
        app: AsyncApp,
        done: impl FnOnce(Option<String>, &mut App) + 'static,
    ) {
        let vm = self.clone();
        let task = app.background_executor().spawn(async move {
            vm.force_stop_sync();
        });
        app.spawn(async move |cx: &mut AsyncApp| {
            task.await;
            let _ = cx.update(|cx| done(None, cx));
        })
        .detach();
    }

    /// Returns the live RFB display session handle for rendering & input in GPUI.
    pub(crate) fn display_session(&self) -> Option<RfbSession> {
        self.state.lock().ok().and_then(|guard| guard.rfb.clone())
    }

    /// Connects, performs one framed JSON request/reply, and closes the socket
    /// inside a single serialized operation so concurrent virtio-serial callers
    /// never deadlock on QEMU's single-client Unix socket.
    pub(crate) fn exchange_agent(
        &self,
        name: &Name,
        request: agent::Request,
        read_timeout: Duration,
        write_timeout: Duration,
        cx: &mut App,
    ) -> Task<agent::Result<Vec<u8>>> {
        let transport = self.spec.agent_transport.clone();
        let agent_sock = self.runtime.agent_sock.clone();
        let tcp_port = self.runtime.agent_tcp_host_port;
        let lock = self.agent_lock.clone();
        let name = name.clone();

        cx.background_executor().spawn(async move {
            match transport {
                AgentTransport::VirtioSerial => {
                    let _held = lock
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let deadline = Instant::now() + agent::CONNECT;
                    let stream = loop {
                        match UnixStream::connect(&agent_sock) {
                            Ok(stream) => break stream,
                            Err(error) => {
                                if Instant::now() >= deadline {
                                    return Err(agent::Error::Unreachable {
                                        name,
                                        reason: error.to_string(),
                                    });
                                }
                                std::thread::sleep(Duration::from_millis(25));
                            }
                        }
                    };
                    stream
                        .set_read_timeout(Some(read_timeout))
                        .map_err(agent::Error::Io)?;
                    stream
                        .set_write_timeout(Some(write_timeout))
                        .map_err(agent::Error::Io)?;
                    agent::exchange_on(&stream, &request, None)
                }
                AgentTransport::Tcp { auth_token, .. } => {
                    if let Err(reason) = (AgentTransport::Tcp {
                        guest_port: 1,
                        auth_token: auth_token.clone(),
                    })
                    .validate()
                    {
                        return Err(agent::Error::Unreachable {
                            name,
                            reason: reason.to_owned(),
                        });
                    }
                    let Some(port) = tcp_port else {
                        return Err(agent::Error::Unreachable {
                            name,
                            reason: "no forwarded TCP port configured".to_owned(),
                        });
                    };
                    let stream =
                        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), agent::CONNECT)
                            .map_err(|error| agent::Error::Unreachable {
                                name,
                                reason: error.to_string(),
                            })?;
                    stream
                        .set_read_timeout(Some(read_timeout))
                        .map_err(agent::Error::Io)?;
                    stream
                        .set_write_timeout(Some(write_timeout))
                        .map_err(agent::Error::Io)?;
                    agent::exchange_on(&stream, &request, Some(&auth_token))
                }
                AgentTransport::Vsock => Err(agent::Error::Unreachable {
                    name,
                    reason: "AF_VSOCK transport is not active; configure virtio_serial".to_owned(),
                }),
                AgentTransport::None => Err(agent::Error::Unreachable {
                    name,
                    reason: "guest agent transport is disabled in qemu.json".to_owned(),
                }),
            }
        })
    }

    /// Folder path of this VM on disk.
    #[allow(dead_code)]
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }
}

/// Generates a fresh 16-byte random machine identity for deterministic MAC
/// address and cloud-init `instance-id` derivation.
pub(crate) fn new_identity() -> Vec<u8> {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes.to_vec()
}

/// Copies the host OVMF/AAVMF NVRAM template into `efi_vars` so each VM gets
/// its own writable UEFI variable store.
pub(crate) fn create_efi_vars(efi_vars: &Path, secure_boot: bool) -> Result<()> {
    let host = HostCapabilities::probe();
    let pair = if secure_boot {
        host.ovmf_secboot
            .as_ref()
            .ok_or_else(|| Error::Framework(host.missing_for_windows().join("; ")))?
    } else {
        host.ovmf
            .as_ref()
            .ok_or_else(|| Error::Framework(host.missing_for_linux().join("; ")))?
    };
    std::fs::copy(&pair.vars_template, efi_vars)
        .map(|_| ())
        .map_err(|source| store::write_error(efi_vars, source))
}
