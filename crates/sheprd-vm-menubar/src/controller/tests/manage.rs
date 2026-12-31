//! Making, copying, renaming, and deleting, through the controller to an
//! embedded broker over machines in memory.

use super::*;
use crate::{
    model::{CAN_SUSPEND, CloneMode},
    prefs::Pref,
};
use sheprd_machine_broker_client::{
    Client,
    protocol::{ClaimTarget, LeaseId, LeasePolicy, OnQuit, Owner, OwnerKind, SettingsChange},
};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct Disks {
    machines: BTreeMap<String, MachineState>,
    images: Vec<String>,
    sandbox: bool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    settings: sheprd_machine_host::Settings,
    /// Machines that may run besides the first.
    more_slots: u32,
}

#[derive(Clone, Default)]
struct Shelf {
    disks: Arc<Mutex<Disks>>,
    /// Holds up every start until the test drops its guard.
    starting: Arc<Mutex<()>>,
    /// Whether a start got that far.
    waiting: Arc<AtomicBool>,
    /// The same for every stop.
    stopping: Arc<Mutex<()>>,
}

impl Shelf {
    fn disks(&self) -> std::sync::MutexGuard<'_, Disks> {
        self.disks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, name: &Name, state: MachineState) -> Result<MachineState> {
        self.disks()
            .machines
            .insert(name.to_string(), state.clone());
        Ok(state)
    }
}

impl Backend for Shelf {
    fn list_machines(&self) -> Result<Vec<BackendMachine>> {
        let disks = self.disks();
        Ok(disks
            .machines
            .iter()
            .map(|(name, state)| BackendMachine {
                network: Default::default(),
                name: name.clone(),
                guest_os: GuestOs::Macos,
                sandbox: disks.sandbox,
                state: state.clone(),
                saved: false,
                ready: false,
                disk_bytes: 0,
            })
            .collect())
    }

    fn list_images(&self) -> Result<Vec<ImageInfo>> {
        let disks = self.disks();
        Ok(disks
            .images
            .iter()
            .map(|name| ImageInfo {
                sandbox: disks.sandbox,
                name: name.clone(),
                guest_os: GuestOs::Macos,
                disk_bytes: 0,
            })
            .collect())
    }

    fn capacity(&self) -> Result<CapacityInfo> {
        let disks = self.disks();
        let live = disks
            .machines
            .values()
            .filter(|state| state.is_live())
            .count();
        Ok(CapacityInfo::new(live as u32, 0, 1 + disks.more_slots))
    }

    fn create_from_image(&self, name: &Name, _image: &Name) -> Result<()> {
        self.set(name, MachineState::Stopped).map(|_| ())
    }

    fn fork_machine(&self, _source: &Name, name: &Name) -> Result<()> {
        self.set(name, MachineState::Stopped).map(|_| ())
    }

    fn delete_machine(&self, name: &Name) -> Result<()> {
        self.disks().machines.remove(name.as_str());
        Ok(())
    }

    fn rename_machine(&self, name: &Name, new_name: &Name) -> Result<()> {
        self.delete_machine(name)?;
        self.set(new_name, MachineState::Stopped).map(|_| ())
    }

    fn save_image(&self, _machine: &Name, image: &Name) -> Result<ImageInfo> {
        self.disks().images.push(image.to_string());
        Ok(ImageInfo {
            sandbox: self.disks().sandbox,
            name: image.to_string(),
            guest_os: GuestOs::Macos,
            disk_bytes: 0,
        })
    }

    fn delete_image(&self, image: &Name) -> Result<()> {
        self.disks().images.retain(|name| name != image.as_str());
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn configure(
        &self,
        _: &Name,
        patch: sheprd_machine_host::Patch,
    ) -> Result<sheprd_machine_host::Settings> {
        let mut disks = self.disks();
        if !disks.sandbox {
            return Err(unsupported());
        }
        assert_eq!(patch.display, None);
        disks.settings = patch.apply(disks.settings);
        Ok(disks.settings)
    }

    fn start(&self, name: &Name) -> Result<MachineState> {
        self.waiting.store(true, Ordering::SeqCst);
        let _held = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
        self.set(name, MachineState::Running)
    }

    fn suspend(&self, name: &Name) -> Result<MachineState> {
        if !CAN_SUSPEND {
            return Err(unsupported());
        }
        self.set(name, MachineState::Stopped)
    }

    fn stop(&self, name: &Name, _force: bool) -> Result<MachineState> {
        let _held = self.stopping.lock().unwrap_or_else(PoisonError::into_inner);
        self.set(name, MachineState::Stopped)
    }

    fn agent_request(&self, _name: &Name, _request: &AgentRequest) -> Result<serde_json::Value> {
        Err(unsupported())
    }
}

struct Bench {
    controller: MenuController,
    shelf: Shelf,
    dir: TempDir,
}

impl Bench {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let shelf = Shelf::default();
        shelf.disks().images.push("base".into());
        let controller = Self::start(&dir, &shelf, false);
        Self {
            controller,
            shelf,
            dir,
        }
    }

    fn ending_with_app() -> Self {
        let (dir, shelf) = (TempDir::new().unwrap(), Shelf::default());
        shelf.disks().images.push("base".into());
        let controller = Self::start(&dir, &shelf, true);
        Self {
            controller,
            shelf,
            dir,
        }
    }

    fn start(dir: &TempDir, shelf: &Shelf, ends: bool) -> MenuController {
        let config = ControllerConfig {
            mcp_http_bind: Some(SocketAddr::from(([127, 0, 0, 1], 0))),
            machines_end_with_app: ends,
            ..config(dir)
        };
        let shelf = shelf.clone();
        let controller = MenuController::start_with_backend(config, move || shelf.clone());
        wait_for(&controller, "broker online", |snap| snap.connected);
        controller
    }

    /// Quits the app and opens it again over the same files.
    fn restart(&mut self) {
        self.controller.dispatch(MenuAction::Quit);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.controller.is_finished() {
            assert!(Instant::now() < deadline, "still quitting");
            thread::sleep(Duration::from_millis(10));
        }
        self.controller = Self::start(&self.dir, &self.shelf, false);
    }

    /// Runs `action` to its end and returns what the person is told.
    fn run(&self, action: MenuAction) -> String {
        let ticket = self.controller.dispatch(action);
        wait_for(&self.controller, "its ticket", |_| {
            self.controller.is_done(ticket)
        });
        let said = self.controller.feedback().unwrap();
        assert!(!said.failed, "{}", said.text);
        said.text
    }

    fn create(&self, name: &str, keep: bool) -> String {
        self.run(MenuAction::CreateVm {
            image: "base".into(),
            name: name.into(),
            mode: if keep {
                CloneMode::Keep
            } else {
                CloneMode::Temporary
            },
        })
    }

    fn machines(&self) -> Vec<(String, bool)> {
        self.controller
            .snapshot()
            .machines
            .into_iter()
            .map(|machine| (machine.name, machine.state.is_live()))
            .collect()
    }
}

fn is(name: &str, live: bool) -> (String, bool) {
    (name.to_owned(), live)
}

#[test]
fn a_new_machine_starts_when_a_slot_is_free() {
    let bench = Bench::new();
    assert_eq!(bench.create("one", true), "Made and started one");
    assert_eq!(
        bench.create("two", true),
        "Made two. Start it when a slot is free."
    );
    assert_eq!(bench.machines(), [is("one", true), is("two", false)]);
    // A kept machine is nobody's once it is made.
    assert!(bench.controller.snapshot().human_leases.is_empty());
}

#[test]
fn a_temporary_machine_goes_when_the_person_lets_go() {
    let bench = Bench::new();
    bench.create("scratch", false);
    let snapshot = bench.controller.snapshot();
    assert!(snapshot.human_leases.contains("scratch"));
    assert!(snapshot.machines[0].disposable);

    bench.run(MenuAction::KeepVm("scratch".into()));
    bench.run(MenuAction::ReleaseHumanLease("scratch".into()));
    assert_eq!(bench.machines(), [is("scratch", true)]);

    bench.run(MenuAction::StopVm {
        name: "scratch".into(),
        force: false,
    });
    bench.create("other", false);
    bench.run(MenuAction::ReleaseHumanLease("other".into()));
    assert_eq!(bench.machines(), [is("scratch", false)]);
}

#[test]
fn a_machine_is_copied_renamed_saved_and_deleted() {
    let bench = Bench::new();
    bench.create("dev", true);
    bench.run(MenuAction::StopVm {
        name: "dev".into(),
        force: false,
    });
    bench.run(MenuAction::DuplicateVm {
        name: "dev".into(),
        new_name: "copy".into(),
    });
    bench.run(MenuAction::SaveImage {
        machine: "dev".into(),
        image: "golden".into(),
    });
    // Renaming and deleting what the person drives lets go of it first.
    bench.run(MenuAction::TakeOverVm("dev".into()));
    bench.run(MenuAction::RenameVm {
        name: "dev".into(),
        new_name: "work".into(),
    });
    assert_eq!(bench.machines(), [is("copy", false), is("work", false)]);
    bench.run(MenuAction::TakeOverVm("work".into()));
    bench.run(MenuAction::DeleteVm("work".into()));
    bench.run(MenuAction::DeleteVm("copy".into()));
    bench.run(MenuAction::DeleteImage("base".into()));

    let snapshot = bench.controller.snapshot();
    assert!(snapshot.machines.is_empty());
    assert!(snapshot.human_leases.is_empty());
    assert_eq!(snapshot.images.len(), 1);
    assert_eq!(snapshot.images[0].name, "golden");
}

#[test]
fn an_agent_is_connected_by_name_and_loses_its_key_alone() {
    let bench = Bench::new();
    bench.run(MenuAction::ConnectAgent("Codex".into()));
    let setup = bench.controller.take_clipboard().unwrap();
    assert!(setup.contains("Bearer shvm_") && setup.contains("vm_list"));
    bench.run(MenuAction::ConnectApp("Cursor".into()));
    let settings = bench.controller.take_clipboard().unwrap();
    let settings: serde_json::Value = serde_json::from_str(&settings).unwrap();
    assert_eq!(settings["mcpServers"]["sheprd-vm"]["type"], "http");
    bench.run(MenuAction::CopySetupPrompt);
    let prompt = bench.controller.take_clipboard().unwrap();
    assert_eq!(prompt, bench.controller.snapshot().setup_prompt());
    assert!(!prompt.contains("Bearer"), "it needs no key");

    let tokens = bench.controller.snapshot().tokens;
    let codex = tokens.iter().find(|token| token.label == "Codex").unwrap();
    let said = bench.run(MenuAction::RevokeKey(codex.id.clone()));
    assert_eq!(said, "Codex no longer has access");
    let left: Vec<String> = bench
        .controller
        .snapshot()
        .tokens
        .into_iter()
        .filter(|token| !token.revoked)
        .map(|token| token.label)
        .collect();
    assert_eq!(left, ["Cursor"]);
}

#[test]
fn settings_and_choices_are_kept_for_the_next_run() {
    let mut bench = Bench::new();
    let change = |change| MenuAction::ChangeSetting(change);
    let wait = |bench: &Bench, action| {
        let ticket = bench.controller.dispatch(action);
        wait_for(&bench.controller, "its ticket", |_| {
            bench.controller.is_done(ticket)
        });
    };
    wait(&bench, change(SettingsChange::Power { allowed: false }));
    wait(&bench, MenuAction::SetPref(Pref::Connections(false)));
    let check = |snapshot: BrokerSnapshot| {
        assert!(!snapshot.settings.unwrap().agents.power);
        assert!(!snapshot.prefs.connections);
        assert_eq!(snapshot.mcp_http_url, None);
    };
    check(bench.controller.snapshot());

    bench.restart();
    check(bench.controller.snapshot());
}

#[test]
fn quitting_puts_running_machines_away_when_told_to() {
    let bench = Bench::new();
    bench.create("dev", true);
    let ticket = bench
        .controller
        .dispatch(MenuAction::ChangeSetting(SettingsChange::OnQuit {
            value: OnQuit::Suspend,
        }));
    wait_for(&bench.controller, "its ticket", |_| {
        bench.controller.is_done(ticket)
    });
    let shelf = bench.shelf.clone();
    bench.controller.shutdown();
    assert_eq!(shelf.disks().machines["dev"], MachineState::Stopped);
}

/// QEMU ends with the app that started it, so leaving machines running would
/// cut their power.
#[test]
fn quitting_shuts_down_machines_that_would_end_with_the_app() {
    let bench = Bench::ending_with_app();
    bench.create("dev", true);
    wait_for(&bench.controller, "the snapshot", |snapshot| {
        snapshot.machines_end_with_app && snapshot.ended_by_quitting() == ["dev"]
    });
    bench
        .controller
        .dispatch(MenuAction::QuitWith { suspend: false });
    let shelf = bench.shelf.clone();
    bench.controller.shutdown();
    assert_eq!(shelf.disks().machines["dev"], MachineState::Stopped);
}

/// Claims stopped machine `name` as an agent does, over the socket.
fn agent_on(bench: &Bench, name: &str) -> (Client, LeaseId) {
    bench.shelf.disks().more_slots = 1;
    bench
        .shelf
        .disks()
        .machines
        .insert(name.into(), MachineState::Stopped);
    let mut client = Client::connect(bench.controller.socket_path()).unwrap();
    let lease = client
        .claim(
            ClaimTarget::Machine { name: name.into() },
            Owner::new("codex", "Codex", OwnerKind::Agent).unwrap(),
            LeasePolicy::default(),
        )
        .unwrap();
    (client, lease.lease_id)
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// It would lose its power when the app ends right after.
#[test]
fn an_agent_starts_nothing_while_quitting_shuts_machines_down() {
    let bench = Bench::ending_with_app();
    bench.create("dev", true);
    let (mut agent, lease) = agent_on(&bench, "other");
    let gate = Arc::clone(&bench.shelf.stopping);
    let held = gate.lock().unwrap_or_else(PoisonError::into_inner);
    bench.controller.dispatch(MenuAction::Quit);
    wait_until("quitting never began", || bench.controller.is_finishing());
    let refused = agent.start(&lease).unwrap_err();
    assert!(refused.to_string().contains("shutting"), "{refused}");
    drop(held);
    let shelf = bench.shelf.clone();
    bench.controller.shutdown();
    let states: Vec<_> = shelf.disks().machines.values().cloned().collect();
    assert_eq!(states, [MachineState::Stopped, MachineState::Stopped]);
}

#[test]
fn quitting_shuts_down_a_machine_an_agent_was_starting() {
    let bench = Bench::ending_with_app();
    let (mut agent, lease) = agent_on(&bench, "other");
    let gate = Arc::clone(&bench.shelf.starting);
    let held = gate.lock().unwrap_or_else(PoisonError::into_inner);
    let starting = thread::spawn(move || agent.start(&lease).map(|_| ()));
    // The start took the machine's slot once it reaches the held gate.
    let waiting = Arc::clone(&bench.shelf.waiting);
    wait_until("nothing starts", || waiting.load(Ordering::SeqCst));
    bench.controller.dispatch(MenuAction::Quit);
    wait_until("quitting never waited", || bench.controller.is_finishing());
    assert!(!bench.controller.is_finished());
    drop(held);
    let shelf = bench.shelf.clone();
    bench.controller.shutdown();
    let _ = starting.join().unwrap();
    assert_eq!(shelf.disks().machines["other"], MachineState::Stopped);
}

/// A start still under way when the person quits ends first, so the machine it
/// brings up is suspended with the others.
#[test]
fn quitting_waits_for_a_machine_that_is_starting() {
    let bench = Bench::new();
    let gate = Arc::clone(&bench.shelf.starting);
    let held = gate.lock().unwrap_or_else(PoisonError::into_inner);
    bench.controller.dispatch(MenuAction::CreateVm {
        image: "base".into(),
        name: "dev".into(),
        mode: CloneMode::Keep,
    });
    bench
        .controller
        .dispatch(MenuAction::QuitWith { suspend: true });
    let deadline = Instant::now() + Duration::from_secs(5);
    while !bench.controller.is_finishing() {
        assert!(Instant::now() < deadline, "quitting never waited");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!bench.controller.is_finished());

    // Meanwhile agents can still be shut out, but nothing new starts.
    let late = bench.controller.dispatch(MenuAction::CreateVm {
        image: "base".into(),
        name: "late".into(),
        mode: CloneMode::Keep,
    });
    let out = bench.controller.dispatch(MenuAction::EmergencyDisconnect);
    while !(bench.controller.is_done(late) && bench.controller.is_done(out)) {
        assert!(Instant::now() < deadline, "ignored while quitting");
        thread::sleep(Duration::from_millis(10));
    }
    let said = bench.controller.feedback().unwrap();
    assert_eq!((said.ticket, said.failed), (out, false), "{}", said.text);
    assert!(!bench.shelf.disks().machines.contains_key("late"));
    drop(held);
    let shelf = bench.shelf.clone();
    bench.controller.shutdown();
    assert_eq!(shelf.disks().machines["dev"], MachineState::Stopped);
}

#[test]
fn quitting_leaves_machines_running_unless_told_otherwise() {
    let bench = Bench::new();
    bench.create("dev", true);
    let shelf = bench.shelf.clone();
    bench.controller.shutdown();
    assert_eq!(shelf.disks().machines["dev"], MachineState::Running);
}

/// The window's input is checked with the broker itself, which knows that
/// someone else took over before the worker does.
#[test]
fn input_stops_as_soon_as_someone_else_takes_over() {
    use crate::viewer::gate::{Answer, checker};

    let bench = Bench::new();
    bench.create("dev", true);
    bench.run(MenuAction::TakeOverVm("dev".into()));
    let socket = bench.controller.socket_path().to_owned();
    let leases = bench.controller.human_leases();
    let lease = leases.get("dev").unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    let asks = checker(socket.clone(), "dev".into(), move |lease, answer| {
        tell.send((lease, answer)).unwrap();
    })
    .unwrap();
    let ask = || {
        asks.send(lease.clone()).unwrap();
        let (about, answer) = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(about, lease);
        answer
    };
    assert!(matches!(ask(), Answer::Holds { .. }));

    let other = Owner::new("sheprd-ui", "Sheprd", OwnerKind::Human).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    client.take_over("dev", other, None).unwrap();
    assert_eq!(ask(), Answer::Lost);

    leases.forget("dev", &lease);
    assert_eq!(leases.get("dev"), None);
}

#[test]
fn a_template_makes_a_stopped_sandbox_without_holding_its_lease() {
    let bench = Bench::new();
    bench.shelf.disks().sandbox = true;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let mut disks = bench.shelf.disks();
        disks.settings.cpus = 2;
        disks.settings.memory_gib = 2;
    }
    let action = MenuAction::CreateVm {
        image: "base".into(),
        name: "build".into(),
        mode: CloneMode::Sandbox,
    };
    bench.run(action);
    let machine = &bench.controller.snapshot().machines[0];
    assert!(machine.sandbox && !machine.disposable);
    assert_eq!(machine.state, MachineState::Stopped);
    assert!(machine.driver.is_none());
    bench.run(MenuAction::DuplicateVm {
        name: "build".into(),
        new_name: "copy".into(),
    });
    bench.run(MenuAction::SaveImage {
        machine: "copy".into(),
        image: "ci".into(),
    });
    assert!(
        bench
            .controller
            .snapshot()
            .images
            .iter()
            .any(|i| i.name == "ci" && i.sandbox)
    );
    bench.run(MenuAction::StartVm("build".into()));
    bench.run(MenuAction::StopVm {
        name: "build".into(),
        force: false,
    });
    bench.run(MenuAction::DeleteVm("build".into()));
    assert_eq!(bench.machines(), [is("copy", false)]);
}

#[test]
fn a_replaced_sandbox_template_never_starts_or_keeps_a_desktop() {
    let bench = Bench::new();
    let ticket = bench.controller.dispatch(MenuAction::CreateVm {
        image: "base".into(),
        name: "build".into(),
        mode: CloneMode::Sandbox,
    });
    wait_until("template changed", || bench.controller.is_done(ticket));
    assert!(bench.controller.feedback().unwrap().failed);
    assert!(bench.machines().is_empty());
    assert!(!bench.shelf.waiting.load(Ordering::SeqCst));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn sandbox_resources_preserve_other_settings_and_never_preempt_an_agent() {
    use sheprd_machine_host::Patch;
    let bench = Bench::new();
    bench.shelf.disks().sandbox = true;
    let (mut agent, lease) = agent_on(&bench, "build");
    let work = |patch| bench.controller.sandbox_resources("build".into(), patch)();
    let busy = work(Patch::default()).unwrap_err();
    assert_eq!(
        busy.broker_code(),
        Some(sheprd_machine_broker_client::protocol::ErrorCode::Busy)
    );
    agent.release(&lease).unwrap();
    let (_, memory) = work(Patch::default()).unwrap();
    assert_eq!(
        work(Patch {
            cpus: Some(3),
            ..Patch::default()
        })
        .unwrap(),
        (3, memory)
    );
    assert_eq!(work(Patch::default()).unwrap(), (3, memory));
    bench.shelf.disks().sandbox = false;
    assert!(
        work(Patch {
            cpus: Some(6),
            ..Patch::default()
        })
        .is_err()
    );
    assert_eq!(bench.shelf.disks().settings.cpus, 3);
    assert!(agent.list_machines().unwrap()[0].driver.is_none());
}

/// An update would cut it off, and a copy shows in no machine's state.
#[test]
fn work_on_machines_counts_from_the_moment_it_is_asked_for() {
    let bench = Bench::new();
    assert!(!bench.controller.is_busy());
    let ticket = bench.controller.dispatch(MenuAction::CreateVm {
        image: "base".into(),
        name: "dev".into(),
        mode: CloneMode::Keep,
    });
    // Whether it has begun or not, let alone reached the snapshot.
    assert!(bench.controller.is_busy() || bench.controller.is_done(ticket));
    wait_for(&bench.controller, "its ticket", |_| {
        bench.controller.is_done(ticket)
    });
    assert!(!bench.controller.is_busy());

    let setting = MenuAction::SetPref(crate::prefs::Pref::AutoUpdate(true));
    assert!(!setting.holds_update());
}
