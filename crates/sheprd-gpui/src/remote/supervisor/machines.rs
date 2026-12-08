//! Publishes active virtual machine sessions to `sheprd-remote-control` and
//! answers paired phones' on-demand live VM frame requests with sub-millisecond
//! dispatch latency (re-arming immediately after each batch of asks while a
//! phone is connected and a VM is active).

use super::*;
use crate::{SheprdWindow, machine::live, teleport::Host, window::main_window::MainWindow};
use gpui::Context;
use sheprd_remote_control::control::machines::{FrameAsk, FrameFailure, MachineSessions};
use std::collections::VecDeque;

/// How long to wait before retrying after a daemon that does not yet know
/// `MachineFrameAsks` refuses it.
const RETRY: Duration = Duration::from_secs(10);
/// Most concurrent phone frame captures running at once.
const MAX_RUNNING: usize = 4;
/// Maximum queued asks held locally while `MAX_RUNNING` captures are active.
const MAX_PENDING: usize = 32;

#[derive(Default)]
pub(super) struct MachineFrames {
    polling: bool,
    retry_at: Option<Instant>,
    running: usize,
    pending: VecDeque<FrameAsk>,
    last_version: u64,
}

impl SheprdWindow {
    /// Refreshes the active VM sessions snapshot for paired phones whenever
    /// running VMs or pane bindings change.
    pub(crate) fn publish_remote_machines(&self, cx: &mut Context<Self>) {
        Supervisor::refresh_machines(cx);
    }
}

impl Supervisor {
    pub(super) fn refresh_machines(cx: &mut App) {
        let Some(supervisor) = cx.try_global::<Self>() else {
            return;
        };
        if !supervisor.config.enabled {
            return;
        }
        let Health::Running(status) = &supervisor.health else {
            return;
        };
        let boot_id = status.boot_id.clone();
        let update = live::remote_snapshot(boot_id, cx);
        if !update.valid() {
            return;
        }
        let version = live::registry_version(cx);
        let supervisor = cx.global_mut::<Self>();
        supervisor.machine_frames.last_version = version;
        if supervisor.machines.as_deref() != Some(&update) {
            supervisor.machines = Some(Arc::new(update));
            supervisor.poke = true;
        }
    }

    /// Parks a long-poll for phones' VM frame requests whenever a phone is
    /// connected and at least one VM is active. Re-arms immediately on return
    /// so back-to-back live frames never wait for the 500ms supervisor tick.
    pub(super) fn poll_machine_frames(cx: &mut App) {
        Self::refresh_machines(cx);
        let executor = cx.background_executor().clone();
        let supervisor = cx.global_mut::<Self>();
        let phones = matches!(&supervisor.health, Health::Running(status) if status.connected > 0);
        let has_machines = supervisor
            .machines
            .as_deref()
            .is_some_and(|snapshot| !snapshot.machines.is_empty());
        let waiting = supervisor
            .machine_frames
            .retry_at
            .is_some_and(|at| Instant::now() < at);
        if !phones
            || !has_machines
            || waiting
            || supervisor.machine_frames.polling
            || !supervisor.machine_frames.pending.is_empty()
            || supervisor.machine_frames.running >= MAX_RUNNING
        {
            return;
        }
        let Some(address) = supervisor.address.clone() else {
            return;
        };
        supervisor.machine_frames.polling = true;
        let send = supervisor.send;
        let task = executor.spawn(async move { send(&address, &Request::MachineFrameAsks) });
        cx.spawn(async move |cx| {
            let answer = task.await;
            cx.update(|cx| Self::take_machine_frame_asks(cx, answer));
        })
        .detach();
    }

    fn take_machine_frame_asks(cx: &mut App, answer: Result<Response, control::Error>) {
        let supervisor = cx.global_mut::<Self>();
        supervisor.machine_frames.polling = false;
        let Ok(Response::MachineFrameAsks { asks }) = answer else {
            supervisor.machine_frames.retry_at = Some(Instant::now() + RETRY);
            return;
        };
        supervisor.machine_frames.retry_at = None;
        for ask in asks {
            if ask.valid() && supervisor.machine_frames.pending.len() < MAX_PENDING {
                supervisor.machine_frames.pending.push_back(ask);
            }
        }
        Self::drain_machine_frame_asks(cx);
        // Re-arm immediately when capacity remains so the next frame request wakes with <1ms latency.
        Self::poll_machine_frames(cx);
    }

    fn drain_machine_frame_asks(cx: &mut App) {
        loop {
            let next = {
                let supervisor = cx.global_mut::<Self>();
                if supervisor.machine_frames.running >= MAX_RUNNING {
                    None
                } else {
                    supervisor.machine_frames.pending.pop_front()
                }
            };
            let Some(ask) = next else {
                break;
            };
            Self::answer_machine_frame(cx, ask);
        }
    }

    fn answer_machine_frame(cx: &mut App, ask: FrameAsk) {
        let supervisor = cx.global_mut::<Self>();
        let Some(address) = supervisor.address.clone() else {
            return;
        };
        let send = supervisor.send;
        supervisor.machine_frames.running += 1;

        let capture = match ask.host.as_deref() {
            None => live::capture(ask.name, None, ask.width, ask.quality, ask.since, cx),
            Some(endpoint_id) => match resolve_remote_endpoint(endpoint_id, cx) {
                Some(remote) => live::capture(
                    ask.name,
                    Some(remote),
                    ask.width,
                    ask.quality,
                    ask.since,
                    cx,
                ),
                None => Task::ready(Err(FrameFailure::NotFound)),
            },
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let captured = capture.await;
            let answer = live::to_remote_answer(captured);
            let id = ask.id;
            executor
                .spawn(async move {
                    if let Err(error) = send(&address, &Request::MachineFrameAnswer { id, answer }) {
                        tracing::debug!(%error, "The daemon did not take a VM frame answer for a phone");
                    }
                })
                .await;
            cx.update(|cx| {
                let supervisor = cx.global_mut::<Self>();
                supervisor.machine_frames.running =
                    supervisor.machine_frames.running.saturating_sub(1);
                Self::drain_machine_frame_asks(cx);
                Self::poll_machine_frames(cx);
            });
        })
        .detach();
    }
}

fn resolve_remote_endpoint(endpoint_id: &str, cx: &App) -> Option<(Host, String, String)> {
    for window in MainWindow::all(cx) {
        if let Ok(Some(found)) = window.read_with(cx, |view, _| {
            let known = view.endpoints.iter().find(|e| e.id == endpoint_id)?;
            let host = Host::new(&known.connection.target).ok()?;
            Some((host, known.id.clone(), known.label.clone()))
        }) {
            return Some(found);
        }
    }
    None
}

pub(super) fn snapshot_if_unsent(
    current: &Option<Arc<MachineSessions>>,
    sent: &Option<Arc<MachineSessions>>,
) -> Option<Arc<MachineSessions>> {
    current
        .clone()
        .filter(|snapshot| sent.as_ref() != Some(snapshot))
}
