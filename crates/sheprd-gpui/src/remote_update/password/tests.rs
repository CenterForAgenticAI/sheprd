#![allow(clippy::unwrap_used)]

use super::super::{HostUpdate, Install, Phase, Pill, Remote};
use crate::{automations::Machine, teleport::Host};
use std::time::{Duration, Instant};

fn host(phase: Phase) -> HostUpdate {
    let target = sheprd_client::ConnectTarget::Ssh {
        target: "framework".into(),
        session: "default".into(),
    };
    let mut host = HostUpdate::new(crate::automations::Wanted {
        machine: Machine::Ssh("framework".into()),
        label: "framework".into(),
        endpoint: Some("ssh:framework".into()),
        host: Host::new(&target).unwrap(),
    });
    host.read = Some(Ok(Remote {
        phase,
        latest: Some("20261222.388".into()),
        current: Some("20261212.1".into()),
        detail: None,
    }));
    host
}

#[test]
fn an_update_started_here_asks_once_when_the_machine_waits() {
    let now = Instant::now();
    let mut update = host(Phase::Authorizing);
    // Started elsewhere: only the pill says so.
    assert!(!update.prompt_due(now));
    assert!(matches!(
        update.pill(),
        Some(Pill::Password { rejected: false })
    ));
    update.install = Some(Install::new(Some("20261212.1".into()), now));
    assert!(update.prompt_due(now));
    if let Some(install) = update.install.as_mut() {
        install.asked = true;
    }
    assert!(!update.prompt_due(now));
}

#[test]
fn a_sent_password_is_given_time_before_asking_again() {
    let now = Instant::now();
    let mut update = host(Phase::Rejected);
    let mut install = Install::new(None, now);
    install.quiet_until = Some(now + Duration::from_secs(8));
    update.install = Some(install);
    assert!(!update.prompt_due(now));
    assert!(update.prompt_due(now + Duration::from_secs(9)));
    assert!(matches!(
        update.pill(),
        Some(Pill::Password { rejected: true })
    ));
}

#[test]
fn a_machine_that_moved_on_asks_nothing() {
    let now = Instant::now();
    let mut update = host(Phase::Working(crate::remote_update::Step::Checking));
    update.install = Some(Install::new(None, now));
    assert!(!update.prompt_due(now));
    assert!(matches!(update.pill(), Some(Pill::Updating)));
}

#[test]
fn a_timeout_keeps_manual_password_entry_without_prompting_again() {
    use super::super::{Activity, Error, INSTALL_LIMIT};
    let now = Instant::now();
    for phase in [Phase::Authorizing, Phase::Rejected] {
        let mut update = host(phase);
        update.install = Some(Install::new(None, now));
        let later = now + INSTALL_LIMIT;
        update.take(Ok(update.remote().unwrap().clone()), later);
        assert!(matches!(
            update.activity(),
            Activity::Failed(Error::Timeout)
        ));
        assert!(!update.prompt_due(later));
        assert!(!update.startable());
        assert!(matches!(
            update.pill(),
            Some(Pill::Password { rejected }) if rejected == (phase == Phase::Rejected)
        ));
    }
}
