#![allow(clippy::unwrap_used)]
use crate::backend::macos::{confirmed_stopped, find_vm_program};
use sheprd_vm::protocol::{Guest, Machine, Reply, State};
use std::fs;

#[test]
fn finds_vm_program_in_direct_bundle_and_nested_menubar_helper() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("Sheprd.app");
    let vm = app.join("Contents/Helpers/SheprdVM.app/Contents/MacOS/sheprd-vm");
    fs::create_dir_all(vm.parent().unwrap()).unwrap();
    fs::write(&vm, b"stub").unwrap();

    // Direct bundle: Sheprd.app/Contents/MacOS/sheprd-machine-broker
    let broker = app.join("Contents/MacOS/sheprd-machine-broker");
    fs::create_dir_all(broker.parent().unwrap()).unwrap();
    fs::write(&broker, b"stub").unwrap();
    assert_eq!(find_vm_program(&broker).as_deref(), Some(vm.as_path()));

    // Nested helper: Sheprd.app/Contents/Helpers/SheprdVMMenuBar.app/Contents/MacOS/sheprd-vm-menubar
    let menubar = app.join("Contents/Helpers/SheprdVMMenuBar.app/Contents/MacOS/sheprd-vm-menubar");
    fs::create_dir_all(menubar.parent().unwrap()).unwrap();
    fs::write(&menubar, b"stub").unwrap();
    assert_eq!(find_vm_program(&menubar).as_deref(), Some(vm.as_path()));
}

#[test]
fn failed_stop_requires_a_fresh_service_answer() {
    let name = sheprd_machine_host::Name::try_from("sandbox".to_owned()).unwrap();
    assert!(confirmed_stopped(&name, Err(crate::Error::Internal("lost XPC".into()))).is_err());
    assert!(confirmed_stopped(&name, Ok(Reply::Done)).is_err());
    let hello = |machines| {
        Ok(Reply::Hello {
            protocol: 1,
            machines,
            installs: true,
            sandboxes: true,
        })
    };
    assert!(confirmed_stopped(&name, hello(vec![])).is_ok());
    for state in [State::Running, State::Starting, State::Saving] {
        let vm = Machine {
            name: name.to_string(),
            guest: Guest::Linux,
            fit: false,
            revision: 1,
            state,
        };
        assert!(confirmed_stopped(&name, hello(vec![vm])).is_err());
    }
}
