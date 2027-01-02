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
            handoff_notes: false,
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

fn automatic(mut snapshot: BrokerSnapshot) -> BrokerSnapshot {
    snapshot.prefs.auto_update = true;
    snapshot
}

fn idle(snapshot: &BrokerSnapshot) -> Activity<'_> {
    Activity {
        snapshot,
        busy: false,
        quitting: false,
        window_open: true,
    }
}

#[test]
fn an_automatic_update_waits_until_nobody_would_notice() {
    let quiet = automatic(snapshot(Vec::new()));
    assert_eq!(hold(idle(&quiet), Consent::Setting), None);
    let stopped = machine("dev", MachineState::Stopped, false, false);
    let stopped = automatic(snapshot(vec![stopped]));
    assert_eq!(hold(idle(&stopped), Consent::Setting), None);

    let running = machine("dev", MachineState::Running, false, false);
    let running = automatic(snapshot(vec![running]));
    assert_eq!(
        hold(idle(&running), Consent::Setting),
        Some(Hold::Running(vec!["dev".into()]))
    );
    assert_eq!(hold(idle(&running), Consent::Asked), None);

    let mut agents = quiet;
    agents.mcp_http_sessions = 1;
    assert_eq!(hold(idle(&agents), Consent::Setting), Some(Hold::Agents));
    assert_eq!(hold(idle(&agents), Consent::Asked), None);
    let offline = automatic(BrokerSnapshot::default());
    assert_eq!(
        hold(idle(&offline), Consent::Setting),
        Some(Hold::Disconnected)
    );
}

/// Otherwise it would say it is installing for as long as the app runs.
#[test]
fn a_download_nobody_wants_installed_offers_the_button() {
    let off = snapshot(Vec::new());
    assert_eq!(hold(idle(&off), Consent::Setting), Some(Hold::NotAsked));
    assert_eq!(hold(idle(&off), Consent::Asked), None);
    // Stopping one counts even while the setting is on.
    let on = automatic(off);
    assert_eq!(hold(idle(&on), Consent::Resting), Some(Hold::NotAsked));
}

#[test]
fn even_a_wanted_update_waits_for_a_machine_that_is_changing() {
    for state in [MachineState::Starting, MachineState::Saving] {
        let changing = snapshot(vec![machine("dev", state, false, false)]);
        assert_eq!(
            hold(idle(&changing), Consent::Asked),
            Some(Hold::Changing(vec!["dev".into()]))
        );
    }
}

/// Copying a machine shows in no machine's state.
#[test]
fn even_a_wanted_update_waits_for_work_the_machines_do_not_show() {
    let quiet = automatic(snapshot(Vec::new()));
    let busy = Activity {
        busy: true,
        ..idle(&quiet)
    };
    for consent in [Consent::Asked, Consent::Setting] {
        assert_eq!(hold(busy, consent), Some(Hold::Busy));
    }
}

#[test]
fn remote_installs_hold_restarts_until_the_last_worker_finishes() {
    let folder = tempfile::tempdir().unwrap();
    let updates = Updates::with(
        Placement::Standalone,
        Updater::default(),
        folder.path().join(NOTE_NAME),
    );
    let quiet = automatic(snapshot(Vec::new()));
    let tick = || {
        let now = Activity {
            window_open: false,
            ..idle(&quiet)
        };
        assert!(!updates.advance(now));
        updates.inner.borrow().held.clone()
    };

    assert_eq!(tick(), None);
    let first = updates.hold_for_remote_install().unwrap();
    let second = updates.hold_for_remote_install().unwrap();
    assert_eq!(tick(), Some(Hold::Busy));
    std::thread::spawn(move || drop(first)).join().unwrap();
    assert_eq!(tick(), Some(Hold::Busy));
    drop(second);
    assert_eq!(tick(), None);

    updates.inner.borrow_mut().restarting = Some(false);
    assert!(updates.hold_for_remote_install().is_none());
}

#[test]
fn a_hold_says_who_it_waits_for() {
    let said = |hold: Hold| hold.to_string();
    assert_eq!(
        said(Hold::Running(vec!["dev".into()])),
        "Installs once dev has stopped."
    );
    assert_eq!(
        said(Hold::Changing(vec!["dev".into(), "qa".into()])),
        "Installs once dev and qa have started or stopped."
    );
}

/// Being offline at the daily look is no failed update.
#[test]
fn a_failed_look_keeps_the_offer() {
    let offer = Offer {
        version: "20261229.12".into(),
        changes: Vec::new(),
    };
    let after = |offer, only_looked| after_error("why".into(), offer, only_looked);
    assert_eq!(after(Some(&offer), true), Status::Available(offer.clone()));
    assert_eq!(after(Some(&offer), false), Status::Failed("why".into()));
    assert_eq!(after(None, true), Status::Unchecked("why".into()));
}

/// Otherwise the app is gone and nothing opens it again.
#[test]
fn a_new_version_that_cannot_take_over_brings_this_one_back() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(NOTE_NAME);
    let updates = Updates::with(Placement::Standalone, Updater::default(), path.clone());
    let reopened = std::cell::Cell::new(0);
    let reopen = |_: &Updater| {
        reopened.set(reopened.get() + 1);
        Ok(())
    };
    updates.finish_or(reopen);
    assert_eq!(reopened.get(), 0, "any other quit is a quit");

    updates.inner.borrow_mut().restarting = Some(true);
    updates.finish_or(reopen);
    assert_eq!(reopened.get(), 1);
    let again = Updates::with(Placement::Standalone, Updater::default(), path);
    assert_eq!(again.reopen(), Some(true));
    let inner = again.inner.borrow();
    assert!(matches!(inner.outcome, Some(Status::Failed(_))));
    assert_eq!(inner.consent, Consent::Resting);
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
    let consent = || failed.inner.borrow().consent;
    assert_eq!(consent(), Consent::Resting);
    failed.update();
    assert_eq!(consent(), Consent::Asked);
    failed.stop();
    assert_eq!(consent(), Consent::Resting);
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
        assert!(!updates.advance(idle(&snapshot(Vec::new()))));
    }
    let local = Updates::with(Placement::Unpackaged, Updater::default(), note.clone());
    assert!(matches!(local.status(), Status::Off(_)));
    // Quitting for any other reason leaves nothing for the next start.
    local.finish();
    assert!(!note.exists());
}
