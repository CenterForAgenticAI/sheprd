//! The firewall check after a service change: run once the service runs,
//! kept until the next change, and skipped while off or after a failure.

use super::*;

static CHECKS: AtomicUsize = AtomicUsize::new(0);

#[gpui::test]
fn a_service_change_checks_the_firewall_approval(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        let supervisor = cx.global_mut::<Supervisor>();
        supervisor.reconcile = |_, _| Ok(Outcome::Installed);
        supervisor.check_approval = || {
            CHECKS.fetch_add(1, Ordering::SeqCst);
            Approval::ThisBuild
        };
        assert!(!Supervisor::approval_per_build(cx));
        Supervisor::apply_config(cx, RemoteConfig { port: 9000, ..on() });
    });
    cx.run_until_parked();
    assert_eq!(CHECKS.load(Ordering::SeqCst), 1);
    cx.update(|cx| assert!(Supervisor::approval_per_build(cx)));
    // Turning it off drops the warning without asking the firewall.
    cx.update(|cx| Supervisor::apply_config(cx, RemoteConfig::default()));
    cx.run_until_parked();
    assert_eq!(CHECKS.load(Ordering::SeqCst), 1);
    cx.update(|cx| assert!(!Supervisor::approval_per_build(cx)));
}

#[gpui::test]
fn a_restart_checks_again_and_a_failure_clears_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        cx.global_mut::<Supervisor>().check_approval = || Approval::ThisBuild;
        assert!(Supervisor::restart(cx));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(Supervisor::approval_per_build(cx));
        cx.global_mut::<Supervisor>().restart =
            |_| Err(crate::remote::Error::ProgramMissing.into());
        assert!(Supervisor::restart(cx));
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(!Supervisor::approval_per_build(cx)));
}

#[gpui::test]
fn a_signed_daemon_raises_no_warning(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        cx.global_mut::<Supervisor>().check_approval = || Approval::Lasting;
        assert!(Supervisor::restart(cx));
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(!Supervisor::approval_per_build(cx)));
}

fn reached(cx: &mut App, at: Option<u64>) {
    let status = Status {
        local_reached_ms: at,
        ..status(0)
    };
    Supervisor::set_health(cx, Health::Running(Box::new(status)), None);
    Supervisor::refresh_lan_firewall(cx);
}

/// A firewall no rule of which can be read, until a device gets through.
#[gpui::test]
fn a_filtered_port_warns_until_a_device_connects(cx: &mut TestAppContext) {
    use sheprd_remote_control::app::filtered::{Filter, Filtered};
    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        cx.global_mut::<Supervisor>().check_lan = |config, reached| {
            reached.is_none().then(|| {
                Notice::Filtered(Filtered {
                    filter: Filter::Ufw,
                    port: config.port,
                    subnet: "192.168.1.0/24".into(),
                })
            })
        };
        reached(cx, None);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(Supervisor::firewall_warning(cx).is_some());
        let Some(Notice::Filtered(found)) = Supervisor::firewall_notice(cx) else {
            panic!("the firewall is not named");
        };
        let note = filtered_note(&found);
        assert!(
            note.contains("ufw allow proto tcp from 192.168.1.0/24 to any port"),
            "{note}"
        );
        // Without waiting for the next check.
        reached(cx, Some(1));
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(Supervisor::firewall_warning(cx).is_none()));
}

/// A refresh never replaces a firewalld change the person was asked about.
#[gpui::test]
fn a_check_leaves_a_declined_change_alone(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        Supervisor::set_firewall_notice_for_tests(cx, Some(Notice::Declined));
        reached(cx, None);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(matches!(
            Supervisor::firewall_notice(cx),
            Some(Notice::Declined)
        ));
    });
}
