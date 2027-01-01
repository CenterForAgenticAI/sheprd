//! The firewall check after a service change: run once the service runs,
//! kept until the next change, and skipped while off or after a failure.

use super::*;
use sheprd_remote_control::{app::interfaces::Subnet, control::LocalReach};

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

fn subnet() -> Subnet {
    Subnet::new([192, 168, 1, 42].into(), [255, 255, 255, 0].into()).unwrap()
}

fn reached(cx: &mut App, at: Option<u64>) {
    let status = Status {
        local_reached: at
            .map(|at_ms| LocalReach {
                at_ms,
                subnet: subnet(),
            })
            .into_iter()
            .collect(),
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
            reached.is_empty().then(|| {
                Notice::Filtered(Filtered {
                    filter: Filter::Ufw,
                    port: config.port,
                    subnet: subnet(),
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

/// Dismissing hides the warning at once and keeps it, and nothing else can
/// be dismissed.
#[gpui::test]
fn a_dismissed_warning_goes_and_is_kept(cx: &mut TestAppContext) {
    use sheprd_remote_control::app::filtered::{Filter, Filtered};
    static KEPT: std::sync::Mutex<Vec<Filtered>> = std::sync::Mutex::new(Vec::new());
    let found = Filtered {
        filter: Filter::Ufw,
        port: 7443,
        subnet: subnet(),
    };
    cx.update(|cx| {
        Supervisor::fixture(cx, on(), silent_daemon);
        cx.global_mut::<Supervisor>().dismiss_lan = |found| {
            KEPT.lock().unwrap().push(found.clone());
            Ok(())
        };
        Supervisor::set_firewall_notice_for_tests(cx, Some(Notice::Declined));
        assert!(!Supervisor::dismiss_lan(cx));
        Supervisor::set_firewall_notice_for_tests(cx, Some(Notice::Filtered(found.clone())));
        assert!(Supervisor::dismiss_lan(cx));
        assert!(Supervisor::firewall_warning(cx).is_none());
    });
    cx.run_until_parked();
    assert_eq!(*KEPT.lock().unwrap(), [found]);
}

/// At a start, a rule remote control stopped using is asked about while it
/// is on; with it off, starting the app raises no dialog.
#[test]
fn a_leftover_rule_is_asked_about_at_a_start_only_while_on() {
    for enabled in [true, false] {
        let config = RemoteConfig { enabled, ..on() };
        let mut supervisor = Supervisor::default();
        supervisor.record_firewall_plan(&config, Ok(Plan::Approval(Change::Close { port: 9000 })));
        assert_eq!(supervisor.firewall_pending.is_some(), enabled);
    }
}
