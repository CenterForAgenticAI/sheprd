//! Remote daemon restart service selection and script generation for Fleet
//! machines.

use super::*;
use crate::fleet::restart::{
    Service, needs_detached, poll_script, run_detached_with, schedule_script, script, service_for,
    valid_state_dir,
};
use sheprd_client::ConnectTarget;
use std::{collections::VecDeque, sync::atomic::AtomicBool};

#[test]
fn service_selection_matches_machine_standing() {
    assert_eq!(service_for(Standing::Member), Some(Service::RemoteControl));
    assert_eq!(service_for(Standing::Outside), Some(Service::RemoteControl));
    assert_eq!(
        service_for(Standing::Elsewhere),
        Some(Service::RemoteControl)
    );
    assert_eq!(service_for(Standing::Failed), Some(Service::RemoteControl));
    assert_eq!(service_for(Standing::Agent), Some(Service::RelayAgent));
    assert_eq!(service_for(Standing::NoDaemon), None);
    assert_eq!(service_for(Standing::Unchecked), None);
    assert_eq!(service_for(Standing::Removed), None);
    assert_eq!(service_for(Standing::Unknown), None);
}

#[test]
fn scripts_target_each_platform_service_manager() {
    let remote = script(Service::RemoteControl);
    assert!(remote.contains(sheprd_remote_control::app::service::LABEL));
    assert!(remote.contains(sheprd_remote_control::app::service::UNIT));
    assert!(remote.contains("launchctl kickstart -k"));
    assert!(remote.contains("systemctl --user restart"));

    let agent = script(Service::RelayAgent);
    assert!(agent.contains("org.sheprd.relay-agent"));
    assert!(agent.contains("sheprd-relay-agent.service"));
    assert!(agent.contains("launchctl kickstart -k"));
    assert!(agent.contains("systemctl --user restart"));
}

#[test]
fn detached_mode_covers_relay_routes_and_relay_agent() {
    let direct = ConnectTarget::Ssh {
        target: "me@box.example.com".into(),
        session: "default".into(),
    };
    let relay = ConnectTarget::Ssh {
        target: "me@r-0123456789abcdef.sheprd.invalid".into(),
        session: "default".into(),
    };
    assert!(!needs_detached(&direct, Service::RemoteControl));
    assert!(needs_detached(&direct, Service::RelayAgent));
    assert!(needs_detached(&relay, Service::RemoteControl));
    assert!(needs_detached(&relay, Service::RelayAgent));
}

#[test]
fn state_dir_validation_accepts_temp_dirs_and_rejects_unsafe_paths() {
    assert_eq!(
        valid_state_dir("/tmp/sheprd-restart.AbC123\n"),
        Some("/tmp/sheprd-restart.AbC123")
    );
    assert_eq!(
        valid_state_dir("/var/folders/ab/T/sheprd-restart.xyz_12-3"),
        Some("/var/folders/ab/T/sheprd-restart.xyz_12-3")
    );
    assert_eq!(valid_state_dir(""), None);
    assert_eq!(valid_state_dir("/"), None);
    assert_eq!(valid_state_dir("/tmp/other"), None);
    assert_eq!(valid_state_dir("/tmp/sheprd-restart."), None);
    assert_eq!(valid_state_dir("relative/sheprd-restart.abc"), None);
    assert_eq!(valid_state_dir("/tmp/../etc/sheprd-restart.abc"), None);
    assert_eq!(valid_state_dir("/tmp/sheprd-restart.abc\nrm -rf /"), None);
}

#[test]
fn schedule_and_poll_scripts_detach_and_cap_error_output() {
    let schedule = schedule_script(Service::RelayAgent);
    assert!(schedule.contains("systemd-run --user --no-block --collect"));
    assert!(schedule.contains("nohup sh \"$dir/run.sh\" \"$dir\" </dev/null >/dev/null 2>&1 &"));
    assert!(schedule.contains("mv -f \"$dir/status.part\" \"$dir/status\""));

    let poll = poll_script("/tmp/sheprd-restart.AbC123");
    assert!(poll.contains("head -c 2048 \"$dir/err\""));
    assert!(poll.contains("rm -rf \"$dir\""));
}

#[test]
fn detached_restart_survives_tunnel_drop_and_verifies_result() {
    let mut responses: VecDeque<Result<Vec<u8>, sheprd_client::Error>> = VecDeque::from([
        Ok(b"/tmp/sheprd-restart.AbC123\n".to_vec()),
        Err(sheprd_client::Error::Io(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "connection closed",
        ))),
        Ok(b"pending\n".to_vec()),
        Ok(b"ok\n".to_vec()),
    ]);
    let mut calls = 0usize;
    let result = run_detached_with(
        Service::RelayAgent,
        &AtomicBool::new(false),
        |_, _| {
            calls += 1;
            responses.pop_front().unwrap()
        },
        |_| true,
        || false,
    );
    assert!(result.is_ok(), "unexpected error: {result:?}");
    assert_eq!(calls, 4);
}

#[test]
fn detached_restart_reports_service_error_without_retrying() {
    let mut responses: VecDeque<Result<Vec<u8>, sheprd_client::Error>> = VecDeque::from([
        Ok(b"/tmp/sheprd-restart.AbC123\n".to_vec()),
        Ok(b"failed\nservice org.sheprd.relay-agent is not installed on this host\n".to_vec()),
    ]);
    let mut calls = 0usize;
    let result = run_detached_with(
        Service::RelayAgent,
        &AtomicBool::new(false),
        |_, _| {
            calls += 1;
            responses.pop_front().unwrap()
        },
        |_| true,
        || false,
    );
    let Err(Error::Restart(detail)) = result else {
        panic!("expected Error::Restart, got {result:?}");
    };
    assert!(detail.contains("not installed"), "{detail}");
    assert_eq!(calls, 2);
}

#[test]
fn detached_restart_returns_transport_error_if_host_never_reconnects() {
    let mut responses: VecDeque<Result<Vec<u8>, sheprd_client::Error>> = VecDeque::from([
        Ok(b"/tmp/sheprd-restart.AbC123\n".to_vec()),
        Err(sheprd_client::Error::Io(std::io::Error::new(
            std::io::ErrorKind::ConnectionReset,
            "connection closed",
        ))),
    ]);
    let result = run_detached_with(
        Service::RelayAgent,
        &AtomicBool::new(false),
        |_, _| responses.pop_front().unwrap(),
        |_| true,
        || true,
    );
    assert!(matches!(result, Err(Error::Run(_))));
}
