//! Remote daemon restart service selection and script generation for Fleet
//! machines.

use super::*;
use crate::fleet::restart::{Service, script, service_for};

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
