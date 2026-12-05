//! Add Device's **Nearby Sheprd**: another computer's Sheprd within
//! Bluetooth range that is on another network, with no route between the
//! two (`docs/relay-plan.md`, Adding a nearby Sheprd from another network).
//!
//! The other computer opens Remote control > Pair device. Here, the
//! Bluetooth helper scans ([`Station::scan`]) and lists the computers it
//! finds; picking one starts `sheprd-remote-control desktop-pair`
//! ([`Pairing`]), whose frames this page carries over Bluetooth. Both
//! screens then show one code; once the other computer's user allows it,
//! the machine is checked through its relays and saved as a device.
//! Nothing here holds a key or decides anything: the child and the other
//! computer's daemon do.

mod fleet;
mod hosts;
pub(super) mod link;
mod render;

use super::Page;
use crate::SheprdWindow;
use crate::i18n::fl;
use crate::remote::nearby::{self, Event, Radio, Scanner, Station, desktop::Pairing};
use gpui::{prelude::*, *};
use sheprd_client::{HostProbe, SavedHost};
use sheprd_remote_control::control::{
    desktop::{PairOutput, frame_bytes},
    fleet::bluetooth::ApprovedFleet,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// How often the page reads what the helper and the child said.
const POLL: Duration = Duration::from_millis(100);
/// The most computers listed at once.
const MAX_FOUND: usize = 16;
/// The session saved devices use.
const SESSION: &str = "default";

pub(in crate::menu) struct NearbySetup {
    /// Identifies this dialog opening for peer-host discovery callbacks: stays
    /// fixed while this page lives, whereas `attempt` advances on each pair,
    /// enroll, or cancel. Stale callbacks from an earlier opening see a
    /// different id and never touch a reopened dialog.
    discovery_id: u64,
    /// The attempt under way ([`next_attempt`]): each opening, pick, and
    /// cancel starts a new one, so a result arriving late for an earlier
    /// attempt, even from a page since closed and reopened, is dropped.
    attempt: u64,
    /// Computers showing Pair device, in the order they were found.
    found: Vec<Found>,
    /// Hosts saved on other connected computers (e.g. `studio` on `m4max`)
    /// that can be added directly through relays.
    remote_hosts: Vec<hosts::DiscoveredHost>,
    /// Connected peers still being queried for their saved hosts.
    remote_searching: usize,
    /// Cancels in-flight peer host discovery when the page closes.
    discovery_cancel: Arc<AtomicBool>,
    /// Cancels an in-flight peer-mediated enrollment when cancelled or closed.
    enroll_cancel: Option<Arc<AtomicBool>>,
    /// Keeps discovery and enrollment tasks alive while the page lives.
    _remote_tasks: Vec<Task<()>>,
    /// Why the last attempt stopped, in the person's words.
    error: Option<String>,
    /// The running `desktop-pair`, while one does.
    pairing: Option<Pairing>,
    /// The radio as scanning sees it; `None` until the helper says.
    radio: Option<Radio>,
    /// Keeps the helper scanning while the page lives.
    scanner: Option<Scanner>,
    /// Where a pairing link is pasted, for a computer on any network.
    link: Entity<crate::search_input::SearchInput>,
    /// Where the user pastes a peer-discovered host's out-of-band `SHA256:...`
    /// SSH host key fingerprint before enrolling.
    fingerprint: Entity<crate::search_input::SearchInput>,
    step: Step,
    /// Reads the helper and the child until the page goes.
    _poll: Option<Task<()>>,
}

impl Drop for NearbySetup {
    fn drop(&mut self) {
        self.discovery_cancel.store(true, Ordering::Release);
        if let Some(cancel) = &self.enroll_cancel {
            cancel.store(true, Ordering::Release);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    /// Core Bluetooth's id for it; empty for a computer named by a pairing
    /// link, which no radio carries.
    peripheral: String,
    name: String,
}

impl Found {
    /// The peripheral to talk to over Bluetooth, unless a link named it.
    fn bluetooth(&self) -> Option<&str> {
        Some(self.peripheral.as_str()).filter(|peripheral| !peripheral.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Looking,
    /// Connecting over Bluetooth, then starting the child.
    Connecting(Found),
    /// The code exchange is under way.
    Exchanging(Found),
    /// Both screens show `code`; `claimed` once the other computer asks
    /// its user. A pairing link's `code` is empty until the claim brings
    /// it.
    Code {
        computer: Found,
        code: String,
        claimed: bool,
    },
    /// Reading `computer`'s SSH host keys through the connected host `via`
    /// without enrolling or sending relay listen tokens yet.
    Inspecting {
        computer: String,
        via: String,
    },
    /// Phase 1 inspection returned SSH host keys; awaiting explicit
    /// confirmation of the host key fingerprints before enrolling this desktop
    /// or sharing relay listen tokens.
    ConfirmHostKey(Box<hosts::PendingInspection>),
    /// Enrolling this computer on `computer` through the connected host `via`
    /// after the user confirmed its SSH host key fingerprints.
    Enrolling {
        computer: String,
        via: String,
    },
    /// Allowed: checking the machine through its relays, then saving it.
    Saving(String),
}

/// A number no attempt in this process had before: windows and reopened
/// pages share it.
pub(super) fn next_attempt() -> u64 {
    static ATTEMPTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    ATTEMPTS.fetch_add(1, Ordering::Relaxed)
}

/// What became of saving a paired machine.
enum Outcome {
    Saved,
    Refused(String),
}

impl NearbySetup {
    /// How many computers it found (over Bluetooth or on other connected
    /// hosts), for the rail.
    pub(in crate::menu) fn found(&self) -> usize {
        self.found.len() + self.remote_hosts.len()
    }
}

impl Step {
    /// The computer being paired with, while one is.
    fn computer(&self) -> Option<&Found> {
        match self {
            Self::Connecting(found) | Self::Exchanging(found) => Some(found),
            Self::Code { computer, .. } => Some(computer),
            Self::Looking
            | Self::Inspecting { .. }
            | Self::ConfirmHostKey(_)
            | Self::Enrolling { .. }
            | Self::Saving(_) => None,
        }
    }
}

impl SheprdWindow {
    /// Shows the page and starts scanning Bluetooth and connected peers.
    pub(super) fn open_add_nearby(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scanner = Station::scan(cx);
        let link = link::input(self, cx);
        let fingerprint = fingerprint_input(self, cx);
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let alive = this.update_in(cx, |this, window, cx| this.poll_nearby(window, cx));
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        });
        let discovery_id = next_attempt();
        let discovery_cancel = Arc::new(AtomicBool::new(false));
        let peers = self.nearby_peer_hosts();
        let known = self.nearby_known_local();
        let remote_searching = if cfg!(test) { 0 } else { peers.len() };
        self.menu.nearby_setup = Some(NearbySetup {
            discovery_id,
            attempt: next_attempt(),
            found: Vec::new(),
            remote_hosts: Vec::new(),
            remote_searching,
            discovery_cancel: Arc::clone(&discovery_cancel),
            enroll_cancel: None,
            _remote_tasks: Vec::new(),
            error: None,
            pairing: None,
            radio: None,
            scanner,
            link,
            fingerprint,
            step: Step::Looking,
            _poll: Some(poll),
        });
        if !cfg!(test) && !peers.is_empty() {
            self.start_remote_host_discovery(discovery_id, peers, known, discovery_cancel, cx);
        }
        window.focus(&self.menu.focus.clone(), cx);
        self.menu.page = Some(Page::AddNearby);
    }

    /// Enabled remote hosts on this computer whose saved devices can be
    /// queried, connected ones first, deduplicated by machine.
    fn nearby_peer_hosts(&self) -> Vec<hosts::PeerHost> {
        let mut machines = Vec::new();
        let mut connected = Vec::new();
        let mut others = Vec::new();
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if !endpoint.enabled || endpoint.id == crate::endpoint::LOCAL {
                continue;
            }
            let target = &endpoint.connection.target;
            let Some(machine) =
                crate::automations::Machine::of(target).filter(|machine| !machine.is_local())
            else {
                continue;
            };
            if machines.contains(&machine) {
                continue;
            }
            machines.push(machine);
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            let core = crate::core_terminals::Host::Remote(crate::browser::scope(endpoint));
            let online = live.status.is_connected() || self.core_terminals.is_connected(&core);
            let peer = hosts::PeerHost {
                id: endpoint.id.clone(),
                label: crate::notifications::safe_text(&endpoint.label, 64),
                target: target.clone(),
            };
            if online {
                connected.push(peer);
            } else {
                others.push(peer);
            }
        }
        connected.extend(others);
        connected.truncate(hosts::MAX_PEERS);
        connected
    }

    /// Snapshot of this computer and all saved endpoints for filtering peer
    /// discovery results.
    fn nearby_known_local(&self) -> hosts::KnownLocal {
        let local_name = nearby::host_name();
        let saved = self
            .endpoints
            .iter()
            .filter_map(|endpoint| Some(endpoint.saved_ssh()?.0));
        hosts::KnownLocal::from_endpoints(&local_name, saved)
    }

    /// Queries every connected peer in parallel on the background executor
    /// and merges discovered hosts as each peer answers. Every callback checks
    /// `discovery_id` and `cancel` so a closed and reopened dialog is never
    /// modified by searches from an earlier opening.
    fn start_remote_host_discovery(
        &mut self,
        discovery_id: u64,
        peers: Vec<hosts::PeerHost>,
        mut known: hosts::KnownLocal,
        cancel: Arc<AtomicBool>,
        cx: &mut Context<Self>,
    ) {
        let executor = cx.background_executor().clone();
        let enriched = executor.spawn(async move {
            known.enrich_blocking();
            Arc::new(known)
        });
        let task = cx.spawn(async move |this, cx| {
            let known = enriched.await;
            if cancel.load(Ordering::Acquire) {
                return;
            }
            for peer in peers {
                let cancel = Arc::clone(&cancel);
                let known = Arc::clone(&known);
                let found = executor.spawn(async move { hosts::discover_peer(&peer, &cancel) });
                let peer_this = this.clone();
                let peer_task = cx.spawn(async move |cx| {
                    let candidates = found.await;
                    let _ = peer_this.update(cx, |this, cx| {
                        this.apply_remote_hosts(discovery_id, &known, candidates, cx);
                    });
                });
                let alive = this.update(cx, |this, _| {
                    if let Some(setup) = &mut this.menu.nearby_setup
                        && setup.discovery_id == discovery_id
                    {
                        setup._remote_tasks.push(peer_task);
                        return true;
                    }
                    false
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        });
        if let Some(setup) = &mut self.menu.nearby_setup {
            setup._remote_tasks.push(task);
        }
    }

    /// Applies one peer's discovery result only if `discovery_id` still
    /// matches the open dialog and discovery has not been cancelled.
    fn apply_remote_hosts(
        &mut self,
        discovery_id: u64,
        known: &hosts::KnownLocal,
        candidates: Vec<hosts::DiscoveredHost>,
        cx: &mut Context<Self>,
    ) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        if setup.discovery_id != discovery_id || setup.discovery_cancel.load(Ordering::Acquire) {
            return;
        }
        setup.remote_searching = setup.remote_searching.saturating_sub(1);
        hosts::merge_discovered(&mut setup.remote_hosts, known, candidates);
        cx.notify();
    }

    /// Phase 1: inspects the host at `index` in `remote_hosts` read-only
    /// through its connected peer and shows its SSH host key fingerprints for
    /// explicit confirmation before any desktop keys or relay tokens are sent.
    pub(super) fn add_remote_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        if setup.step != Step::Looking {
            return;
        }
        let Some(host) = setup.remote_hosts.get(index).cloned() else {
            return;
        };
        if let Some(old) = setup.enroll_cancel.take() {
            old.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        setup.enroll_cancel = Some(Arc::clone(&cancel));
        setup.error = None;
        setup.attempt = next_attempt();
        let attempt = setup.attempt;
        setup.step = Step::Inspecting {
            computer: host.label.clone(),
            via: host.via_label.clone(),
        };
        let inspected = cx
            .background_executor()
            .spawn(async move { hosts::inspect_via_peer(&host, &cancel) });
        let task = cx.spawn(async move |this, cx| {
            let outcome = inspected.await;
            let _ = this.update(cx, |this, cx| {
                let Some(setup) = &mut this.menu.nearby_setup else {
                    return;
                };
                if setup.attempt != attempt {
                    return;
                }
                setup.enroll_cancel = None;
                match outcome {
                    Ok(pending) => {
                        setup
                            .fingerprint
                            .update(cx, |input, cx| input.set_text_at("", 0, cx));
                        setup.step = Step::ConfirmHostKey(Box::new(pending));
                        cx.notify();
                    }
                    Err(message) => {
                        setup.step = Step::Looking;
                        setup.error = Some(message);
                        cx.notify();
                    }
                }
            });
        });
        if let Some(setup) = &mut self.menu.nearby_setup {
            setup._remote_tasks.push(task);
        }
        cx.notify();
    }

    /// Phase 2: runs only after the user pastes a matching out-of-band
    /// `SHA256:...` host key fingerprint and confirms **Trust and
    /// add**. Enrolls this desktop without sending private relay tokens,
    /// validates the route-key-attested answer against the confirmed
    /// fingerprint, saves the pinned relay record, and probes over relays.
    pub(super) fn confirm_remote_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        let Step::ConfirmHostKey(pending) = &setup.step else {
            return;
        };
        let pending = (**pending).clone();
        let entered = setup.fingerprint.read(cx).text().to_owned();
        let Some(confirmed) = hosts::matches_confirmed_fingerprint(&pending, &entered) else {
            setup.error = Some(fl!(
                "devices-nearby-confirm-host-key-mismatch",
                computer = pending.computer.as_str()
            ));
            cx.notify();
            return;
        };
        setup
            .fingerprint
            .update(cx, |input, cx| input.set_text_at("", 0, cx));
        if let Some(old) = setup.enroll_cancel.take() {
            old.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        setup.enroll_cancel = Some(Arc::clone(&cancel));
        setup.error = None;
        setup.attempt = next_attempt();
        let attempt = setup.attempt;
        setup.step = Step::Enrolling {
            computer: pending.computer.clone(),
            via: pending.host.via_label.clone(),
        };
        let relays: Vec<String> = self
            .config
            .remote
            .relays()
            .iter()
            .map(|relay| relay.endpoint.clone())
            .collect();
        let enrolled = cx.background_executor().spawn(async move {
            hosts::enroll_confirmed_via_peer(&pending, &confirmed, &relays, &cancel)
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = enrolled.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(setup) = &mut this.menu.nearby_setup else {
                    return;
                };
                if setup.attempt != attempt {
                    return;
                }
                setup.enroll_cancel = None;
                match outcome {
                    Ok(saved) => {
                        let label = crate::notifications::safe_text(&saved.label, 64);
                        setup.step = Step::Saving(label.clone());
                        this.save_nearby_with_retries(saved.target, label, None, true, window, cx);
                    }
                    Err(message) => {
                        setup.step = Step::Looking;
                        setup.error = Some(message);
                        cx.notify();
                    }
                }
            });
        });
        if let Some(setup) = &mut self.menu.nearby_setup {
            setup._remote_tasks.push(task);
        }
        cx.notify();
    }

    /// Reads what the helper and the child said; whether to keep polling.
    fn poll_nearby(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return false;
        };
        let mut events = Vec::new();
        if let Some(scanner) = &setup.scanner {
            while let Ok(event) = scanner.events.try_recv() {
                events.push(event);
            }
        }
        let mut outputs = Vec::new();
        if let Some(pairing) = &setup.pairing {
            while let Ok(output) = pairing.outputs.try_recv() {
                outputs.push(output);
            }
        }
        let changed = !events.is_empty() || !outputs.is_empty();
        for event in events {
            self.nearby_event(event, cx);
        }
        for output in outputs {
            self.nearby_output(output, window, cx);
        }
        if changed {
            cx.notify();
        }
        true
    }

    fn nearby_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        match event {
            Event::CentralRadio(radio) => setup.radio = Some(radio),
            Event::Found { peripheral, name } => {
                let known = setup
                    .found
                    .iter()
                    .any(|found| found.peripheral == peripheral);
                if !known && setup.found.len() < MAX_FOUND {
                    setup.found.push(Found { peripheral, name });
                }
            }
            Event::Connected { peripheral } => {
                let Step::Connecting(found) = &setup.step else {
                    return;
                };
                if found.peripheral != peripheral {
                    return;
                }
                let found = found.clone();
                self.start_nearby_pairing(found, None, cx);
            }
            Event::PeripheralFrame { peripheral, data } => {
                let ours = setup
                    .step
                    .computer()
                    .is_some_and(|found| found.peripheral == peripheral);
                if let (true, Some(pairing)) = (ours, &setup.pairing) {
                    pairing.frame(&data);
                }
            }
            Event::PeripheralDisconnected { peripheral } => {
                setup.found.retain(|found| found.peripheral != peripheral);
                // Once both screens show the code, Bluetooth has done its
                // part: the claim goes through the relays.
                let lost = matches!(
                    &setup.step,
                    Step::Connecting(found) | Step::Exchanging(found) if found.peripheral == peripheral
                );
                if lost {
                    let name = setup.step.computer().map(|found| found.name.clone());
                    setup.error = Some(fl!(
                        "devices-nearby-lost",
                        computer = name.unwrap_or_default()
                    ));
                    self.stop_nearby_pairing(cx);
                }
            }
            // Pairing's and presence's own events never reach a scanner.
            _ => {}
        }
    }

    /// Starts `desktop-pair` for `found`, over Bluetooth or from `link`,
    /// and keeps it for the attempt under way.
    fn start_nearby_pairing(&mut self, found: Found, link: Option<String>, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        let attempt = setup.attempt;
        setup.step = Step::Exchanging(found.clone());
        let name = nearby::host_name();
        let started = cx
            .background_executor()
            .spawn(async move { Pairing::spawn(&name, link.as_deref()) });
        cx.spawn(async move |this, cx| {
            let started = started.await;
            let _ = this.update(cx, |this, cx| {
                let Some(setup) = &mut this.menu.nearby_setup else {
                    return;
                };
                if setup.attempt != attempt || setup.step != Step::Exchanging(found) {
                    return;
                }
                match started {
                    Ok(pairing) => setup.pairing = Some(pairing),
                    Err(error) => {
                        setup.error = Some(fl!(
                            "devices-nearby-failed",
                            error = crate::i18n::errors::Localize::localize(&error)
                        ));
                        this.stop_nearby_pairing(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn nearby_output(&mut self, output: PairOutput, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        match output {
            PairOutput::Frame { data } => {
                let (Some(peripheral), Some(data)) = (
                    setup.step.computer().and_then(Found::bluetooth),
                    frame_bytes(&data),
                ) else {
                    return;
                };
                Station::send(cx, nearby::peripheral_frame(peripheral, &data));
            }
            // A link's: the code comes with the claim.
            PairOutput::Linked {
                computer,
                fleet,
                pairing,
            } => {
                self.nearby_output(
                    PairOutput::Code {
                        code: String::new(),
                        computer,
                        fleet,
                        pairing,
                    },
                    window,
                    cx,
                );
            }
            // The claim goes at once, so the other computer shows Allow
            // while this one shows the code, and brings the two into one
            // fleet when one of them is in one: that computer's Allow
            // says so.
            PairOutput::Code {
                code,
                computer,
                fleet,
                pairing,
            } => {
                let Some(found) = setup.step.computer().cloned() else {
                    return;
                };
                setup.step = Step::Code {
                    computer: Found {
                        name: crate::notifications::safe_text(&computer, 64),
                        ..found
                    },
                    code,
                    claimed: false,
                };
                self.nearby_claim(fleet.as_ref(), pairing, cx);
            }
            PairOutput::Claimed { code: claimed_code } => {
                if let Step::Code { claimed, code, .. } = &mut setup.step {
                    *claimed = true;
                    // A link's code, which only the claim's answer brings.
                    if let Some(claimed_code) = claimed_code
                        && code.is_empty()
                        && claimed_code.len() == 6
                        && claimed_code.bytes().all(|byte| byte.is_ascii_digit())
                    {
                        *code = claimed_code;
                    }
                }
            }
            PairOutput::Paired {
                target,
                label,
                fleet,
            } => {
                let label = crate::notifications::safe_text(&label, 64);
                if let Some(peripheral) = setup.step.computer().and_then(Found::bluetooth) {
                    Station::send(cx, nearby::disconnect(peripheral));
                }
                setup.pairing = None;
                setup.step = Step::Saving(label.clone());
                self.save_nearby(target, label, fleet, window, cx);
            }
            PairOutput::Failed { message } => {
                setup.error = Some(fl!(
                    "devices-nearby-failed",
                    error = crate::notifications::safe_text(&message, 300)
                ));
                self.stop_nearby_pairing(cx);
            }
        }
    }

    /// Picks a found computer: connects to it over Bluetooth, and the code
    /// exchange starts once it is ready.
    fn pair_nearby(&mut self, peripheral: &str, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        if setup.step != Step::Looking {
            return;
        }
        let Some(found) = setup
            .found
            .iter()
            .find(|found| found.peripheral == peripheral)
            .cloned()
        else {
            return;
        };
        setup.error = None;
        setup.attempt = next_attempt();
        Station::send(cx, nearby::connect(&found.peripheral));
        setup.step = Step::Connecting(found);
        cx.notify();
    }

    /// Stops the pairing under way, if any, and goes back to the list.
    fn stop_nearby_pairing(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.menu.nearby_setup else {
            return;
        };
        if let Some(cancel) = setup.enroll_cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        if let Some(peripheral) = setup.step.computer().and_then(Found::bluetooth) {
            Station::send(cx, nearby::disconnect(peripheral));
        }
        // Dropping the child closes its input, which cancels. A save under
        // way still finishes, as the other computer already allowed it, but
        // its answer no longer moves this page. A claim cancelled before its
        // Allow leaves the fleet free again.
        setup.pairing = None;
        if matches!(setup.step, Step::Code { .. } | Step::Exchanging(_)) {
            crate::fleet::Fleet::release_pairing(cx, setup.attempt);
        }
        setup.attempt = next_attempt();
        setup.step = Step::Looking;
        cx.notify();
    }

    /// Checks the paired machine through its relays and saves it.
    fn save_nearby(
        &mut self,
        target: String,
        label: String,
        fleet: Option<ApprovedFleet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_nearby_with_retries(target, label, fleet, false, window, cx);
    }

    fn save_nearby_with_retries(
        &mut self,
        target: String,
        label: String,
        fleet: Option<ApprovedFleet>,
        retry_relay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let attempt = self
            .menu
            .nearby_setup
            .as_ref()
            .map_or(0, |setup| setup.attempt);
        let tmux = self.config.terminal_backend == crate::config::TerminalBackend::Tmux;
        let saving = target.clone();
        let saved = cx
            .background_executor()
            .spawn(async move { save(&saving, &label, tmux, retry_relay) });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = saved.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Paired: the fleet finishes over the SSH the pairing opened,
                // whatever this page does next. The other computer already
                // acted on its Allow, so a Herdr check or a device save that
                // failed here never drops it; `paired` retries its own SSH.
                match fleet {
                    Some(fleet) => crate::fleet::bluetooth::paired(cx, target, fleet, attempt),
                    None => crate::fleet::Fleet::release_pairing(cx, attempt),
                }
                let Some(setup) = &mut this.menu.nearby_setup else {
                    return;
                };
                if setup.attempt != attempt {
                    return;
                }
                match outcome {
                    Outcome::Saved if this.menu.page != Some(Page::AddNearby) => {
                        this.menu.nearby_setup = None;
                        cx.notify();
                    }
                    Outcome::Saved => this.dismiss_menu(window, cx),
                    Outcome::Refused(message) => {
                        setup.step = Step::Looking;
                        setup.error = Some(message);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(in crate::menu) fn add_nearby_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composing = self.menu.nearby_setup.as_ref().is_some_and(|setup| {
            setup.link.read(cx).is_composing() || setup.fingerprint.read(cx).is_composing()
        });
        if composing {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter"
                if self
                    .menu
                    .nearby_setup
                    .as_ref()
                    .is_some_and(|setup| matches!(setup.step, Step::ConfirmHostKey(_))) =>
            {
                self.confirm_remote_host(window, cx)
            }
            "enter" if !self.menu.opened_without_user_gesture() => self.pair_from_link(cx),
            "enter" => {}
            "escape" => {
                let pairing = self
                    .menu
                    .nearby_setup
                    .as_ref()
                    .is_some_and(|setup| setup.step != Step::Looking);
                if pairing {
                    self.stop_nearby_pairing(cx);
                } else {
                    self.dismiss_menu(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }
}

/// Input field where the user pastes a peer-discovered host's out-of-band
/// `SHA256:...` SSH host key fingerprint before enrolling.
pub(super) fn fingerprint_input(
    view: &SheprdWindow,
    cx: &mut Context<SheprdWindow>,
) -> Entity<crate::search_input::SearchInput> {
    let input = cx.new(crate::search_input::SearchInput::new);
    input.update(cx, |input, cx| {
        input.set_appearance(view.config.ui.clone(), view.theme.clone(), cx);
        input.set_placeholder(&fl!("devices-nearby-confirm-host-key-placeholder"), cx);
    });
    input
}

/// Checks Herdr on the paired machine through its relays and saves it when
/// a compatible copy, or herdr-core, answers. A stopped server is fine: the
/// bridge starts it on the first connection. The same machine paired again
/// keeps its device. When `retry_relay` is set (after enrolling through
/// another host), retries briefly while the target's relay listener or relay
/// agent registers this computer's dial key. Blocking: runs on the background
/// executor.
fn save(target: &str, label: &str, tmux: bool, retry_relay: bool) -> Outcome {
    let attempts = if retry_relay { 4 } else { 1 };
    let mut probe = sheprd_client::ssh::probe_terminals(
        target,
        SESSION,
        sheprd_client::HostKeys::of(target),
        tmux,
    );
    for _ in 1..attempts {
        if !matches!(probe, Ok(HostProbe::SshFailed(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1_500));
        probe = sheprd_client::ssh::probe_terminals(
            target,
            SESSION,
            sheprd_client::HostKeys::of(target),
            tmux,
        );
    }
    match probe {
        Ok(HostProbe::Tmux | HostProbe::Core | HostProbe::Running | HostProbe::Stopped) => {
            let host = SavedHost {
                id: uuid::Uuid::new_v4().simple().to_string(),
                label: label.to_owned(),
                target: target.to_owned(),
                session: SESSION.to_owned(),
                enabled: true,
            };
            match sheprd_client::store_saved_host(false, &host) {
                Ok(_) => Outcome::Saved,
                Err(error) => {
                    // The log's context.
                    // i18n: data
                    crate::storage_warning::warn_storage_failure("Save nearby device", &error);
                    Outcome::Refused(fl!(
                        "devices-nearby-save-failed",
                        computer = label,
                        error = error.to_string()
                    ))
                }
            }
        }
        Ok(HostProbe::Missing | HostProbe::Outdated) => {
            Outcome::Refused(fl!("devices-nearby-no-herdr", computer = label))
        }
        Ok(HostProbe::SshFailed(_)) => {
            Outcome::Refused(fl!("devices-nearby-no-answer", computer = label))
        }
        Err(error) => Outcome::Refused(fl!(
            "devices-nearby-save-failed",
            computer = label,
            error = error.to_string()
        )),
    }
}

#[cfg(test)]
mod tests;
