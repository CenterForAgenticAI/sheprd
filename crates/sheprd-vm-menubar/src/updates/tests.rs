#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_machine_broker_client::protocol::{GuestOs, LeaseRole, LeaseSummary, Owner, OwnerKind};

fn machine(name: &str, state: MachineState, driven: bool, disposable: bool) -> MachineInfo {
    MachineInfo {
        network: Default::default(),
        sandbox: false,
        name: name.into(),
        guest_os: GuestOs::Macos,
        state,
        saved: false,
        ready: true,
        disk_bytes: 0,
        driver: driven.then(|| LeaseSummary {
            owner: Owner::new("codex", "Codex", OwnerKind::Agent).unwrap(),
            role: LeaseRole::Driver,
            disposable,
            source_image: None,
            expires_in_seconds: 60,
            paused_for_human: None,
        }),
        watchers: 0,
        disposable,
        source_image: None,
        parked: None,
    }
}

fn snapshot(machines: Vec<MachineInfo>) -> BrokerSnapshot {
    BrokerSnapshot {
        connected: true,
        embedded_broker: true,
        machines,
        ..BrokerSnapshot::default()
    }
}

#[test]
fn an_automatic_update_waits_until_nobody_would_notice() {
    assert_eq!(held(&snapshot(Vec::new()), false, true), None);
    let stopped = machine("dev", MachineState::Stopped, false, false);
    assert_eq!(held(&snapshot(vec![stopped]), false, true), None);

    let running = snapshot(vec![machine("dev", MachineState::Running, false, false)]);
    assert_eq!(
        held(&running, false, true).as_deref(),
        Some("Installs once dev has stopped.")
    );
    assert_eq!(held(&running, true, true), None);

    let mut idle = snapshot(Vec::new());
    idle.mcp_http_sessions = 1;
    assert!(held(&idle, false, true).is_some());
    assert_eq!(held(&idle, true, true), None);
    assert!(held(&BrokerSnapshot::default(), false, true).is_some());
}

/// Otherwise it would say it is installing for as long as the app runs.
#[test]
fn a_download_nobody_wants_installed_offers_the_button() {
    let idle = snapshot(Vec::new());
    assert!(held(&idle, false, false).is_some());
    assert_eq!(held(&idle, true, false), None);
}

#[test]
fn even_a_wanted_update_waits_for_a_machine_that_is_changing() {
    for state in [MachineState::Starting, MachineState::Saving] {
        let changing = snapshot(vec![machine("dev", state, false, false)]);
        assert!(held(&changing, true, true).is_some());
    }
}

#[test]
fn the_sheet_says_what_the_restart_costs() {
    assert_eq!(consequences(&snapshot(Vec::new())).len(), 1);

    let mut busy = snapshot(vec![
        machine("mine", MachineState::Running, false, false),
        machine("qa", MachineState::Running, true, false),
        machine("scratch", MachineState::Running, true, true),
    ]);
    let said = consequences(&busy).join(" ");
    assert!(said.contains("Your 2 machines keep running."), "{said}");
    assert!(said.contains("loses its turn"), "{said}");
    assert!(said.contains("can be deleted: scratch."), "{said}");

    busy.machines.retain(|machine| machine.name != "mine");
    assert_eq!(
        consequences(&busy)[0],
        "The app restarts. qa keeps running."
    );

    // A service of its own keeps serving the agents meanwhile.
    busy.embedded_broker = false;
    assert_eq!(
        consequences(&busy),
        ["The app restarts. Your 2 machines keep running."]
    );
}

#[test]
fn the_note_is_read_once_and_tells_success_from_failure() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(NOTE_NAME);
    let note = Note {
        from: "20261229.9".into(),
        window: true,
    };
    fs::write(&path, serde_json::to_vec(&note).unwrap()).unwrap();
    assert_eq!(note.outcome("20261229.12"), Status::Updated);
    assert!(matches!(note.outcome("20261229.9"), Status::Failed(_)));

    let started = Updates::with(Placement::Standalone, Updater::default(), path.clone());
    assert_eq!(started.reopen(), Some(true));
    assert!(!path.exists());
    assert!(started.inner.borrow().outcome.is_some());
    let again = Updates::with(Placement::Standalone, Updater::default(), path);
    assert_eq!(again.reopen(), None);
}

/// Otherwise an app that updates itself would restart over and over.
#[test]
fn automatic_updates_rest_after_one_failed_or_was_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(NOTE_NAME);
    let note = Note {
        from: APP_VERSION.into(),
        window: false,
    };
    fs::write(&path, serde_json::to_vec(&note).unwrap()).unwrap();
    let failed = Updates::with(Placement::Standalone, Updater::default(), path.clone());
    assert!(failed.inner.borrow().resting);
    failed.update();
    assert!(!failed.inner.borrow().resting);
    failed.stop();
    assert!(failed.inner.borrow().resting);
}

#[test]
fn a_copy_that_cannot_update_says_why_and_never_restarts() {
    let folder = tempfile::tempdir().unwrap();
    let note = folder.path().join(NOTE_NAME);
    for (placement, status) in [
        (Placement::Bundled, Status::Bundled),
        (Placement::ReadOnly, Status::ReadOnly),
    ] {
        let updates = Updates::with(placement, Updater::default(), note.clone());
        assert_eq!(updates.status(), status);
        updates.update();
        assert!(!updates.advance(&snapshot(Vec::new()), false, true));
    }
    let local = Updates::with(Placement::Unpackaged, Updater::default(), note.clone());
    assert!(matches!(local.status(), Status::Off(_)));
    // Quitting for any other reason leaves nothing for the next start.
    local.finish();
    assert!(!note.exists());
}
