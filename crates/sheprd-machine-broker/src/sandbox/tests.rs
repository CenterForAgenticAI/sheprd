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
    images: Arc<Mutex<Vec<ImageInfo>>>,
    /// Simulates replacement of an image between selection and use.
    replaced: bool,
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
            network: Default::default(),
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
        Ok(self.images.lock().unwrap().clone())
    }

    fn capacity(&self) -> Result<CapacityInfo> {
        Ok(CapacityInfo::new(0, 0, 2))
    }

    fn create_from_image(&self, name: &Name, image: &Name) -> Result<()> {
        let images = self.images.lock().unwrap();
        let template = images
            .iter()
            .find(|item| item.name == image.as_str())
            .unwrap();
        self.machines
            .lock()
            .unwrap()
            .push((name.to_string(), template.sandbox && !self.replaced));
        Ok(())
    }

    fn fork_machine(&self, _: &Name, _: &Name) -> Result<()> {
        unsupported()
    }

    fn delete_machine(&self, name: &Name) -> Result<()> {
        let mut machines = self.machines.lock().unwrap_or_else(PoisonError::into_inner);
        machines.retain(|(known, _)| known != name.as_str());
        Ok(())
    }

    fn save_image(&self, _: &Name, image: &Name) -> Result<ImageInfo> {
        let info = ImageInfo {
            name: image.to_string(),
            guest_os: GuestOs::Linux,
            sandbox: true,
            disk_bytes: 42,
        };
        self.images.lock().unwrap().push(info.clone());
        Ok(info)
    }

    fn start(&self, _: &Name) -> Result<MachineState> {
        Ok(MachineState::Running)
    }

    fn suspend(&self, _: &Name) -> Result<MachineState> {
        unsupported()
    }

    fn stop(&self, _: &Name, _: bool) -> Result<MachineState> {
        Ok(MachineState::Stopped)
    }

    fn agent_request(&self, _: &Name, request: &AgentRequest) -> Result<serde_json::Value> {
        match request {
            AgentRequest::Exec { argv, .. } if argv == &["test", "arg"] => Ok(serde_json::json!({
                "ok": true, "stdout": "", "stderr": "", "truncated": false, "timed_out": false, "status": 7
            })),
            _ => unsupported(),
        }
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
fn sandbox(shelf: &Shelf, args: &str) -> std::result::Result<ExitCode, String> {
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
    run(&all)
}

#[test]
fn a_desktop_machine_is_left_alone() {
    let shelf = Shelf::default();
    let both = [("ubuntu".to_owned(), false), ("box".to_owned(), true)];
    *shelf.machines.lock().unwrap() = both.to_vec();
    for args in [
        "delete ubuntu",
        "stop ubuntu",
        "run ubuntu -- true",
        "template ubuntu dev",
        "import ubuntu",
        "diff ubuntu",
    ] {
        let refused = sandbox(&shelf, args).unwrap_err();
        assert!(refused.contains("ubuntu is not a sandbox"), "{refused}");
    }
    assert!(sandbox(&shelf, "delete none").is_err());
    assert_eq!(shelf.names(), ["ubuntu", "box"]);
    assert_eq!(sandbox(&shelf, "stop box").unwrap(), ExitCode::SUCCESS);
    assert_eq!(sandbox(&shelf, "delete box").unwrap(), ExitCode::SUCCESS);
    assert_eq!(shelf.names(), ["ubuntu"]);
}

#[test]
fn a_sandbox_is_only_called_made_once_it_is_there() {
    let mut shelf = Shelf::default();
    let error = sandbox(&shelf, "new box").unwrap_err();
    assert!(error.contains("box was not made"), "{error}");
    shelf.makes = true;
    assert_eq!(sandbox(&shelf, "new box").unwrap(), ExitCode::SUCCESS);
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

#[test]
fn a_failed_checkout_never_claims_a_guest_or_consumes_a_warm_clone() {
    use sheprd_machine_broker_client::protocol::{
        MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, WireResponse, read_frame, write_frame,
    };
    use std::{io::Read as _, os::unix::net::UnixListener};

    let shelf = Shelf::default();
    shelf.machines.lock().unwrap().push(("box".into(), true));
    shelf
        .save_image(
            &Name::try_from("box".to_owned()).unwrap(),
            &Name::try_from("dev".to_owned()).unwrap(),
        )
        .unwrap();
    for (action, target) in [("import", "box"), ("task", "dev")] {
        let engine = BrokerEngine::new(shelf.clone());
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("broker.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let mut client = Client::connect(&socket).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let opts = parse_options(&[
            target.into(),
            dir.path().join("missing").display().to_string(),
        ])
        .unwrap();
        std::thread::scope(|scope| {
            let server = scope.spawn(move || {
                let request: Request = read_frame(&stream, MAX_REQUEST_BYTES).unwrap();
                assert!(matches!(
                    request,
                    Request::ListMachines | Request::ListImages
                ));
                let reply = engine.handle(request).unwrap();
                write_frame(&stream, &WireResponse::ok(reply), MAX_RESPONSE_BYTES).unwrap();
                // Even a claim followed immediately by release would write here.
                assert_eq!(stream.read(&mut [0]).unwrap(), 0);
            });
            let result = if action == "task" {
                template::task(&mut client, &opts, &words("test arg"))
            } else {
                workspace::run(action, &mut client, &opts)
            };
            drop(client);
            server.join().unwrap();
            assert!(result.unwrap_err().contains("cannot pack the checkout"));
        });
    }
}

#[test]
fn templates_make_permanent_clones_and_single_use_tasks() {
    let shelf = Shelf::default();
    shelf.machines.lock().unwrap().push(("base".into(), true));
    assert_eq!(
        sandbox(&shelf, "template base dev").unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        sandbox(&shelf, "clone dev named").unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(shelf.names(), ["base", "named"]);
    assert_eq!(
        sandbox(&shelf, "task dev -- test arg").unwrap(),
        ExitCode::from(7)
    );
    assert!(sandbox(&shelf, "task dev -- unknown").is_err());
    assert_eq!(shelf.names(), ["base", "named"]);
}

#[test]
fn a_desktop_template_or_replaced_image_is_never_run_or_kept() {
    let shelf = Shelf {
        replaced: true,
        ..Shelf::default()
    };
    for sandbox in [true, false] {
        shelf.images.lock().unwrap().push(ImageInfo {
            name: if sandbox { "changed" } else { "desktop" }.into(),
            guest_os: GuestOs::Linux,
            sandbox,
            disk_bytes: 42,
        });
    }
    for image in ["desktop", "changed"] {
        assert!(sandbox(&shelf, &format!("task {image} -- test arg")).is_err());
        assert!(sandbox(&shelf, &format!("clone {image} named")).is_err());
        assert!(shelf.names().is_empty());
    }
}
