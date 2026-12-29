//! The commands, against a broker over machines in memory.

use super::*;
use sheprd_machine_broker::{
    Backend, BackendMachine, BrokerEngine, Error, Result, install::Install, server,
};
use sheprd_machine_broker_client::protocol::{CapacityInfo, GuestOs, ImageInfo, MachineState};
use sheprd_machine_host::Name;
use sheprd_machine_protocol::Request as AgentRequest;
use std::sync::{Arc, Mutex, PoisonError};

/// Machines by name, and whether each is a sandbox.
#[derive(Clone, Default)]
struct Shelf {
    machines: Arc<Mutex<Vec<(String, bool)>>>,
    /// Whether an install that ends leaves a machine.
    makes: bool,
}

impl Shelf {
    fn names(&self) -> Vec<String> {
        let machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
        machines.iter().map(|(name, _)| name.clone()).collect()
    }
}

fn unsupported<T>() -> Result<T> {
    Err(Error::Unsupported("not in this test".into()))
}

impl Backend for Shelf {
    fn list_machines(&self) -> Result<Vec<BackendMachine>> {
        let machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
        let listed = machines.iter().map(|(name, sandbox)| BackendMachine {
            name: name.clone(),
            guest_os: GuestOs::Linux,
            sandbox: *sandbox,
            state: MachineState::Stopped,
            saved: false,
            ready: false,
            disk_bytes: 0,
        });
        Ok(listed.collect())
    }

    fn list_images(&self) -> Result<Vec<ImageInfo>> {
        Ok(Vec::new())
    }

    fn capacity(&self) -> Result<CapacityInfo> {
        Ok(CapacityInfo::new(0, 0, 2))
    }

    fn create_from_image(&self, _: &Name, _: &Name) -> Result<()> {
        unsupported()
    }

    fn fork_machine(&self, _: &Name, _: &Name) -> Result<()> {
        unsupported()
    }

    fn delete_machine(&self, name: &Name) -> Result<()> {
        let mut machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
        machines.retain(|(known, _)| known != name.as_str());
        Ok(())
    }

    fn save_image(&self, _: &Name, _: &Name) -> Result<ImageInfo> {
        unsupported()
    }

    fn start(&self, _: &Name) -> Result<MachineState> {
        unsupported()
    }

    fn suspend(&self, _: &Name) -> Result<MachineState> {
        unsupported()
    }

    fn stop(&self, _: &Name, _: bool) -> Result<MachineState> {
        Ok(MachineState::Stopped)
    }

    fn agent_request(&self, _: &Name, _: &AgentRequest) -> Result<serde_json::Value> {
        unsupported()
    }

    fn begin_linux_install(&self, install: Arc<Install>) -> Result<()> {
        if self.makes {
            let mut machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
            machines.push((install.machine().to_string(), true));
        }
        // Without a machine, its row goes as when someone dismisses a failure.
        install.finish(Ok(()));
        Ok(())
    }
}

/// Runs `sandbox` with `args` against a broker over `shelf`.
fn sandbox(shelf: &Shelf, args: &str) -> std::result::Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let private = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(dir.path(), private).unwrap();
    let socket = dir.path().join("broker.sock");
    let engine = Arc::new(BrokerEngine::new(shelf.clone()));
    let _serving = server::serve_on(&socket, engine).unwrap();
    let (own, command) = args.split_once(" -- ").unwrap_or((args, ""));
    let mut all = words(own);
    all.extend(["--socket".into(), socket.display().to_string()]);
    if !command.is_empty() {
        all.push("--".into());
        all.extend(words(command));
    }
    run(&all).map(|_| ())
}

#[test]
fn a_desktop_machine_is_left_alone() {
    let shelf = Shelf::default();
    let both = [("ubuntu".to_owned(), false), ("box".to_owned(), true)];
    *shelf.machines.lock().unwrap() = both.to_vec();
    for args in ["delete ubuntu", "stop ubuntu", "run ubuntu -- true"] {
        let refused = sandbox(&shelf, args).unwrap_err();
        assert!(refused.contains("ubuntu is not a sandbox"), "{refused}");
    }
    assert!(sandbox(&shelf, "delete none").is_err());
    assert_eq!(shelf.names(), ["ubuntu", "box"]);
    sandbox(&shelf, "stop box").unwrap();
    sandbox(&shelf, "delete box").unwrap();
    assert_eq!(shelf.names(), ["ubuntu"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_sandbox_is_only_called_made_once_it_is_there() {
    let mut shelf = Shelf::default();
    let error = sandbox(&shelf, "new box").unwrap_err();
    assert!(error.contains("box was not made"), "{error}");
    shelf.makes = true;
    sandbox(&shelf, "new box").unwrap();
    assert_eq!(shelf.names(), ["box"]);
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn the_guests_options_are_not_this_programs() {
    let args = words("box --socket /s -- ls --json -- x");
    let (own, command) = split_command(&args);
    assert_eq!(own, words("box --socket /s"));
    assert_eq!(command, words("ls --json -- x"));
    assert!(split_command(&words("box")).1.is_empty());
}

#[test]
fn progress_moves_in_tens_and_takes_an_unknown_size() {
    let downloading = |done_bytes, total_bytes| {
        progress(&InstallPhase::Downloading {
            done_bytes,
            total_bytes,
        })
    };
    assert_eq!(downloading(0, 0), "Downloading");
    assert_eq!(
        downloading(19_000_000, 100_000_000),
        "Downloading 100 MB: 10%"
    );
    assert_eq!(downloading(5, 5), "Downloading 0 MB: 100%");
}
