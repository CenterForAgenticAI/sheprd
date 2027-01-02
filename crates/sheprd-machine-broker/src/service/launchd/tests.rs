use super::*;
use std::{
    cell::{Cell, RefCell},
    os::unix::{net::UnixListener, process::ExitStatusExt},
    process::ExitStatus,
    sync::mpsc,
};

/// A launchd with an old service loaded, which is gone after `looks` looks.
struct Fake {
    calls: RefCell<Vec<String>>,
    loaded: Cell<bool>,
    ending: Cell<u32>,
    looks: u32,
}

impl Fake {
    fn new(looks: u32) -> Self {
        Self {
            calls: RefCell::default(),
            loaded: Cell::new(true),
            ending: Cell::new(0),
            looks,
        }
    }

    fn run(&self, args: &[&str]) -> Result<Output> {
        self.calls.borrow_mut().push(args[0].to_owned());
        let works = match args[0] {
            "bootout" => {
                self.ending.set(self.looks);
                self.loaded.get()
            }
            "print" => {
                let left = self.ending.get();
                self.loaded.set(left > 0);
                self.ending.set(left.saturating_sub(1));
                left > 0
            }
            "bootstrap" => !self.loaded.replace(true),
            other => panic!("unexpected launchctl {other}"),
        };
        Ok(Output {
            status: ExitStatus::from_raw(if works { 0 } else { 5 << 8 }),
            stdout: Vec::new(),
            stderr: b"5: Input/output error".to_vec(),
        })
    }

    fn replace(&self, has_socket: impl FnMut() -> bool) -> Result<()> {
        Launchd {
            run: |args: &[&str]| self.run(args),
            domain: "gui/1".into(),
            target: "gui/1/test".into(),
            unload_timeout: POLL * 4,
            bind_timeout: POLL * 2,
        }
        .replace(Path::new("/test.plist"), has_socket)
    }
}

#[test]
fn a_new_service_is_loaded_only_once_the_old_one_is_gone() {
    let launchd = Fake::new(2);
    launchd.replace(|| true).unwrap();
    assert_eq!(
        *launchd.calls.borrow(),
        ["bootout", "print", "print", "print", "bootstrap"]
    );
    assert!(launchd.loaded.get());
}

#[test]
fn nothing_is_loaded_over_a_service_that_does_not_end() {
    let launchd = Fake::new(u32::MAX);
    let error = launchd.replace(|| true).unwrap_err();
    assert!(error.to_string().contains("did not stop"), "{error}");
    assert!(
        !launchd
            .calls
            .borrow()
            .iter()
            .any(|call| call == "bootstrap")
    );
}

#[test]
fn a_service_that_never_gets_its_socket_is_unloaded_again() {
    let launchd = Fake::new(1);
    let error = launchd.replace(|| false).unwrap_err();
    assert!(matches!(error, Error::Busy(_)), "{error}");
    assert!(!launchd.loaded.get());
    assert!(launchd.calls.borrow().ends_with(&[
        "bootstrap".into(),
        "bootout".into(),
        "print".into(),
        "print".into()
    ]));
}

#[test]
fn a_socket_is_owned_only_by_the_process_that_answers() {
    let dir = crate::test_dir::private_dir();
    let socket = dir.path().join("broker.sock");
    let me = std::process::id();
    assert!(!owns(&socket, me));
    let _listener = UnixListener::bind(&socket).unwrap();
    assert!(owns(&socket, me));
    assert!(!owns(&socket, me + 1));
}

#[test]
fn a_lock_is_never_on_a_file_that_was_removed() {
    let dir = crate::test_dir::private_dir();
    let path = dir.path().join("test.plist");
    let options = || {
        let mut options = File::options();
        options.create(true).truncate(false).write(true);
        options
    };
    let removed = lock(&path, &options()).unwrap();
    let (got, next) = mpsc::channel();
    let waiting = thread::spawn({
        let path = path.clone();
        move || {
            let file = lock(&path, &options()).unwrap();
            got.send(()).unwrap();
            file
        }
    });
    assert!(next.recv_timeout(POLL).is_err());
    fs::remove_file(&path).unwrap();
    drop(removed);
    next.recv_timeout(Duration::from_secs(5)).unwrap();
    let held = waiting.join().unwrap();
    assert!(File::open(&path).unwrap().try_lock().is_err());
    drop(held);
    assert!(File::open(&path).unwrap().try_lock().is_ok());
}
