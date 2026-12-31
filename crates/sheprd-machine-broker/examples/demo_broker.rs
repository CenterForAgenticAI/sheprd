//! The real broker over made-up machines, for screenshots and screencasts of
//! Sheprd VM where no virtual machine can run, such as inside one.
//!
//! `demo_broker DIR` listens on `DIR/broker.sock` and keeps its state in `DIR`.
//! Two agents drive a Mac each, as real clients would: a person can take over
//! and hand back. `DIR/frames/MACHINE/*.jpg` are the pictures of a machine's
//! screen, shown in turn; each at most 640 pixels wide. Point the app at it:
//!
//! `sheprd-vm-menubar --socket DIR/broker.sock --tokens DIR/tokens.json --no-embedded-broker --no-mcp-http`

use base64::Engine as _;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sheprd_machine_broker::{Backend, BackendMachine, BrokerEngine, Error, Result, server};
use sheprd_machine_broker_client::protocol::{
    CapacityInfo, ClaimTarget, GuestOs, ImageInfo, LeaseId, LeasePolicy, MachineState, Owner,
    OwnerContext, OwnerKind, Reply, Request,
};
use sheprd_machine_host::Name;
use sheprd_machine_protocol::Request as AgentRequest;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const GB: u64 = 1024 * 1024 * 1024;
const SLOTS: u32 = 2;
/// How long each picture of a screen shows.
const FRAME: Duration = Duration::from_secs(3);
const SCREEN: (u32, u32) = (2560, 1600);

struct DemoBackend {
    frames: PathBuf,
    started: Instant,
    machines: Mutex<Vec<BackendMachine>>,
    images: Vec<ImageInfo>,
}

impl DemoBackend {
    fn new(frames: PathBuf) -> Self {
        let machine = |name: &str, guest_os, saved, gb| BackendMachine {
            network: Default::default(),
            name: name.to_owned(),
            guest_os,
            sandbox: false,
            state: MachineState::Stopped,
            saved,
            ready: false,
            disk_bytes: gb * GB,
        };
        let image = |name: &str, gb| ImageInfo {
            name: name.to_owned(),
            guest_os: GuestOs::Macos,
            sandbox: false,
            disk_bytes: gb * GB,
        };
        Self {
            frames,
            started: Instant::now(),
            machines: Mutex::new(vec![
                machine("checkout-qa", GuestOs::Macos, false, 38),
                machine("forecast-ui", GuestOs::Macos, false, 71),
                machine("linux-dev", GuestOs::Linux, false, 12),
                machine("release-qa", GuestOs::Macos, true, 58),
            ]),
            images: vec![image("clean-macos", 31), image("xcode-27", 64)],
        }
    }

    fn with<T>(&self, act: impl FnOnce(&mut Vec<BackendMachine>) -> Result<T>) -> Result<T> {
        act(&mut self.machines.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn set(&self, name: &Name, state: MachineState, saved: bool) -> Result<MachineState> {
        self.with(|machines| {
            let machine = machines
                .iter_mut()
                .find(|machine| machine.name == name.as_str())
                .ok_or_else(|| Error::NotFound(name.as_str().to_owned()))?;
            machine.ready = state == MachineState::Running;
            machine.state = state.clone();
            machine.saved = saved;
            Ok(state)
        })
    }

    fn add(&self, name: &Name, guest_os: GuestOs, disk_bytes: u64) -> Result<()> {
        self.with(|machines| {
            if machines.iter().any(|machine| machine.name == name.as_str()) {
                return Err(Error::AlreadyExists(name.as_str().to_owned()));
            }
            machines.push(BackendMachine {
                network: Default::default(),
                name: name.as_str().to_owned(),
                guest_os,
                sandbox: false,
                state: MachineState::Stopped,
                saved: false,
                ready: false,
                disk_bytes,
            });
            Ok(())
        })
    }

    fn picture(&self, name: &Name) -> Result<PathBuf> {
        let mut pictures: Vec<_> = std::fs::read_dir(self.frames.join(name.as_str()))?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|kind| kind == "jpg"))
            .collect();
        pictures.sort();
        let turn = self.started.elapsed().as_secs() / FRAME.as_secs();
        let at = usize::try_from(turn).unwrap_or(0) % pictures.len().max(1);
        pictures
            .get(at)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("a picture of {}", name.as_str())))
    }
}

impl Backend for DemoBackend {
    fn list_machines(&self) -> Result<Vec<BackendMachine>> {
        self.with(|machines| Ok(machines.clone()))
    }

    fn list_images(&self) -> Result<Vec<ImageInfo>> {
        Ok(self.images.clone())
    }

    fn capacity(&self) -> Result<CapacityInfo> {
        self.with(|machines| {
            let live = machines.iter().filter(|machine| machine.state.is_live());
            let live = u32::try_from(live.count()).unwrap_or(SLOTS);
            Ok(CapacityInfo::new(live, 0, SLOTS))
        })
    }

    fn create_from_image(&self, name: &Name, _image: &Name) -> Result<()> {
        self.add(name, GuestOs::Macos, 2 * GB)
    }

    fn fork_machine(&self, _source: &Name, name: &Name) -> Result<()> {
        self.add(name, GuestOs::Macos, 2 * GB)
    }

    fn delete_machine(&self, name: &Name) -> Result<()> {
        self.with(|machines| {
            machines.retain(|machine| machine.name != name.as_str());
            Ok(())
        })
    }

    fn save_image(&self, _machine: &Name, image: &Name) -> Result<ImageInfo> {
        Err(Error::Unsupported(format!(
            "the demo keeps no image {}",
            image.as_str()
        )))
    }

    fn start(&self, name: &Name) -> Result<MachineState> {
        self.set(name, MachineState::Running, false)
    }

    fn suspend(&self, name: &Name) -> Result<MachineState> {
        self.set(name, MachineState::Stopped, true)
    }

    fn stop(&self, name: &Name, _force: bool) -> Result<MachineState> {
        self.set(name, MachineState::Stopped, false)
    }

    fn agent_request(&self, name: &Name, request: &AgentRequest) -> Result<Value> {
        let AgentRequest::Frame { since, .. } = request else {
            return Ok(json!({ "ok": true, "exit": 0, "stdout": "", "stderr": "" }));
        };
        let path = self.picture(name)?;
        let hash = path.to_string_lossy().into_owned();
        let jpeg = if since.as_ref() == Some(&hash) {
            None
        } else {
            Some(base64::engine::general_purpose::STANDARD.encode(std::fs::read(&path)?))
        };
        let (width, height) = SCREEN;
        Ok(json!({ "ok": true, "hash": hash, "width": width, "height": height, "jpeg": jpeg }))
    }
}

fn owner(id: &str, label: &str, place: Option<(&str, &str)>) -> Owner {
    Owner {
        id: id.to_owned(),
        label: label.to_owned(),
        kind: OwnerKind::Agent,
        context: place.map(|(project, worktree)| {
            Box::new(OwnerContext {
                project: project.to_owned(),
                worktree: Some(worktree.to_owned()),
            })
        }),
    }
}

/// An agent at work: claims `machine`, starts it, and keeps driving it. While
/// a person has the machine its requests are refused, and it waits.
fn drive(engine: &BrokerEngine<DemoBackend>, machine: &str, owner: Owner, need: Option<&str>) {
    let claimed = engine.handle(Request::Claim {
        target: ClaimTarget::Machine {
            name: machine.to_owned(),
        },
        owner,
        policy: LeasePolicy::default(),
    });
    let lease_id: LeaseId = match claimed {
        Ok(Reply::Claimed { lease }) => lease.lease_id,
        other => return eprintln!("{machine}: {other:?}"),
    };
    let ask = |request| {
        if let Err(error) = engine.handle(request) {
            eprintln!("{machine}: {error}");
        }
    };
    ask(Request::Start {
        lease_id: lease_id.clone(),
    });
    if let Some(reason) = need {
        ask(Request::PauseForHuman {
            lease_id: lease_id.clone(),
            reason: reason.to_owned(),
        });
    }
    loop {
        thread::sleep(Duration::from_secs(5));
        ask(Request::Renew {
            lease_id: lease_id.clone(),
            ttl_seconds: None,
        });
    }
}

/// Puts this morning's work in the history the broker just made.
fn seed_history(path: &Path) -> rusqlite::Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| i64::try_from(age.as_millis()).unwrap_or(0));
    let ago = |minutes: i64| now - minutes * 60_000;
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    let person = ("vm-menubar", "macOS Menu Bar", "human", None, None);
    let agent = |id, label, project, worktree| (id, label, "agent", Some(project), Some(worktree));
    let claude = agent("claude", "Claude Code", "forecast", "week-view");
    let fixes = agent("claude-2", "Claude Code", "forecast", "fix-timezones");
    let codex = agent("codex", "Codex", "storefront", "apple-pay");
    let cursor = agent("cursor", "Cursor", "storefront", "receipts");
    for (machine, who, from, to, end) in [
        ("forecast-ui", claude, 222, 153, "parked"),
        ("forecast-ui", person, 153, 138, "handed_back"),
        ("forecast-ui", claude, 138, 41, "released"),
        ("release-qa", cursor, 205, 124, "released"),
        ("release-qa", person, 118, 96, "released"),
        ("linux-dev", codex, 195, 133, "released"),
        ("linux-dev", fixes, 111, 57, "released"),
        ("checkout-qa", codex, 172, 88, "released"),
    ] {
        let (id, label, kind, project, worktree) = who;
        db.execute(
            "INSERT INTO turns (machine, owner_id, owner_label, owner_kind, project, worktree,
                started_ms, seen_ms, ended_ms, end_reason, commands, screenshots, inputs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, 14, 32, 41)",
            params![
                machine,
                id,
                label,
                kind,
                project,
                worktree,
                ago(from),
                ago(to),
                end
            ],
        )?;
    }
    Ok(())
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::args_os().nth(1).ok_or("Usage: demo_broker DIR")?);
    let engine = Arc::new(BrokerEngine::new(DemoBackend::new(dir.join("frames"))));
    engine.keep_settings(dir.join("settings.json"))?;
    let server = server::serve_on(dir.join("broker.sock"), Arc::clone(&engine))?;
    let history = dir.join("history.sqlite3");
    engine.keep_history(history.clone())?;
    // The first answer comes once the file is there.
    engine.handle(Request::History {
        since_ms: None,
        until_ms: None,
        limit: Some(1),
    })?;
    seed_history(&history)?;
    println!("Listening on {}", server.socket_path().display());
    thread::scope(|scope| {
        scope.spawn(|| {
            let claude = owner("claude", "Claude Code", Some(("forecast", "week-view")));
            drive(&engine, "forecast-ui", claude, None);
        });
        scope.spawn(|| {
            let codex = owner("codex", "Codex", Some(("storefront", "apple-pay")));
            let need = "Sign in to the sandbox Apple Account";
            drive(&engine, "checkout-qa", codex, Some(need));
        });
    });
    Ok(())
}
