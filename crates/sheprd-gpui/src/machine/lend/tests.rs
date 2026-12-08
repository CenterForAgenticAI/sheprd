use super::*;

#[test]
fn other_programs_vms_fill_slots_and_stop_lending() {
    let survey = Survey {
        vms: 2,
        tart: false,
    };
    let bounded = survey.capacity_with_limit(1, 2);
    assert_eq!(
        (bounded.in_use, bounded.available, bounded.others),
        (2, 0, 1)
    );
    let expanded = survey.capacity_with_limit(1, 8);
    assert_eq!(
        (
            expanded.in_use,
            expanded.limit,
            expanded.available,
            expanded.others
        ),
        (2, 8, 6, 1)
    );
    assert_eq!(survey.lending(true, 1), Lending::OtherVms { count: 1 });
}

#[test]
fn a_starting_sheprd_vm_is_not_another_programs() {
    // Counted by Sheprd, not yet a process.
    let survey = Survey {
        vms: 0,
        tart: false,
    };
    assert_eq!(survey.capacity(1).others, 0);
    assert_eq!(survey.lending(true, 1), Lending::Lends);
}

#[test]
fn tart_and_the_setting_stop_lending() {
    let tart = Survey { vms: 0, tart: true };
    assert_eq!(tart.lending(true, 0), Lending::Tart);
    let quiet = Survey::default();
    assert_eq!(quiet.lending(false, 0), Lending::Off);
}

#[test]
fn a_tart_folder_with_a_vm_counts_and_hidden_files_do_not() {
    let Ok(folder) = tempfile::tempdir() else {
        return;
    };
    assert!(!keeps_vms(&folder.path().join("missing")));
    assert!(std::fs::write(folder.path().join(".DS_Store"), b"").is_ok());
    assert!(!keeps_vms(folder.path()));
    assert!(std::fs::create_dir(folder.path().join("runner")).is_ok());
    assert!(keeps_vms(folder.path()));
}

#[cfg(target_os = "linux")]
#[test]
fn multithreaded_process_is_counted_once_without_tasks() {
    use std::sync::{Arc, Barrier};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, ThreadKind, UpdateKind};

    let barrier = Arc::new(Barrier::new(2));
    let worker_barrier = barrier.clone();
    let worker = std::thread::spawn(move || {
        worker_barrier.wait();
        worker_barrier.wait();
    });
    barrier.wait();

    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_exe(UpdateKind::Always),
    );
    barrier.wait();
    let _ = worker.join();

    let self_pid = Pid::from_u32(std::process::id());
    let matching_self = system
        .processes()
        .values()
        .filter(|process| process.thread_kind().is_none() && process.pid() == self_pid)
        .count();
    assert_eq!(matching_self, 1);
    assert!(
        system
            .processes()
            .values()
            .all(|process| process.thread_kind() != Some(ThreadKind::Userland)),
        "without_tasks() must not include Linux userland threads as separate processes"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_vm_process_names_match_qemu_system_and_kvm_binaries() {
    for name in ["qemu-system-x86_64", "qemu-system-aarch64", "qemu-kvm"] {
        assert!(is_vm_process_name(OsStr::new(name)), "{name}");
    }
    for other in [
        "qemu-img",
        "swtpm",
        "bash",
        "com.apple.Virtualization.VirtualMachine",
    ] {
        assert!(!is_vm_process_name(OsStr::new(other)), "{other}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_vm_process_name_matches_virtualization_service() {
    assert!(is_vm_process_name(OsStr::new(
        "com.apple.Virtualization.VirtualMachine"
    )));
    assert!(!is_vm_process_name(OsStr::new("qemu-system-aarch64")));
}
