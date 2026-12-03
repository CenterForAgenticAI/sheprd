//! Settings > Fleet, plain hosts: a machine with no Sheprd daemon offers
//! "Share as a plain host", which says the relay agent is installed and
//! installs nothing until a person confirms; a plain host already in the
//! fleet shows as one.
use super::fleet::{ASKED, REMOVED_HOSTS, page, serial};
use super::remote_control::{click, draw};
use super::*;
use crate::{
    device_tags::Daemon,
    fleet::{Fleet, Standing},
};
use sheprd_client::ConnectTarget;
use std::collections::BTreeMap;

/// A window that reaches one SSH machine, `build-01`, which said
/// `standing` when last asked, so the page does not sync it again.
fn reach(cx: &mut VisualTestContext, standing: Standing) {
    cx.update(|_, cx| {
        Fleet::set_standing(cx, "build-01", standing);
        let window = cx.new(|_| ()).entity_id();
        let reachable = BTreeMap::from([(
            "build-01".to_owned(),
            Daemon::Remote(ConnectTarget::Ssh {
                target: "deploy@build-01".into(),
                session: "default".into(),
            }),
        )]);
        Fleet::reach(cx, window, &reachable, &Default::default());
    });
    cx.run_until_parked();
    draw(cx);
}

#[gpui::test]
fn a_machine_without_sheprd_is_shared_as_a_plain_host_only_once_confirmed(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    reach(cx, Standing::NoDaemon);
    // Invite and Share need a Sheprd daemon there.
    assert!(cx.debug_bounds("fleet-machine-0-invite").is_none());
    assert!(cx.debug_bounds("fleet-machine-0-share").is_none());
    click(cx, "fleet-machine-0-share-plain");
    cx.run_until_parked();
    draw(cx);
    // The first click only asks: nothing is installed or signed, and the
    // computers to allow are listed.
    assert!(ASKED.lock().unwrap().is_empty());
    assert!(!cx.update(|_, cx| Fleet::acting(cx, "build-01")));
    assert!(cx.debug_bounds("fleet-machine-0-share-0-toggle").is_some());
    click(cx, "fleet-machine-0-share-1-toggle");
    click(cx, "fleet-machine-0-share-confirm");
    cx.run_until_parked();
    draw(cx);
    // This computer listens on no relay in the stand-in fleet, so the
    // share stops before reaching the machine, and says why.
    assert!(cx.debug_bounds("fleet-error").is_some());
    assert!(ASKED.lock().unwrap().is_empty());
}

#[gpui::test]
fn a_plain_host_in_the_fleet_shows_as_one(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    reach(cx, Standing::Agent);
    assert!(cx.debug_bounds("fleet-machine-0-share-plain").is_none());
    assert!(cx.debug_bounds("fleet-machine-0-invite").is_none());
    assert!(cx.debug_bounds("fleet-machine-0-scrub").is_some());
    assert_eq!(
        cx.update(|_, cx| Fleet::standing(cx, "build-01")),
        Standing::Agent
    );
}

#[gpui::test]
fn a_machine_whose_key_is_not_checked_cannot_be_shared(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    reach(cx, Standing::Unchecked);
    assert!(cx.debug_bounds("fleet-machine-0-share-plain").is_none());
    assert!(cx.debug_bounds("fleet-machine-0-share").is_none());
    assert!(cx.debug_bounds("fleet-machine-0-invite").is_none());
    assert!(cx.debug_bounds("fleet-machine-0-scrub").is_some());
}

#[gpui::test]
fn sharing_a_machine_whose_key_is_not_checked_stops_before_reaching_it(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    reach(cx, Standing::NoDaemon);
    sheprd_client::set_host_keys("deploy@build-01", sheprd_client::HostKeys::Skip);
    click(cx, "fleet-machine-0-share-plain");
    click(cx, "fleet-machine-0-share-confirm");
    cx.run_until_parked();
    draw(cx);
    sheprd_client::set_host_keys("deploy@build-01", sheprd_client::HostKeys::Verify);
    assert!(cx.debug_bounds("fleet-error").is_some());
    assert!(!cx.update(|_, cx| Fleet::acting(cx, "build-01")));
    assert!(ASKED.lock().unwrap().is_empty());
}

#[gpui::test]
fn plain_host_share_card_appears_with_relays_and_runs_explicit_share(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    reach(cx, Standing::NoDaemon);
    // Without relays on this computer's host record, the bulk-share card stays hidden.
    assert!(cx.debug_bounds("fleet-share-plain-card").is_none());

    // Once this computer has a relay, the card offers to share the plain host.
    cx.update(|_, cx| {
        let mut view = Fleet::view(cx).cloned().unwrap();
        view.hosts[0]
            .relays
            .push("https://relay.example.com".into());
        Fleet::set_view(cx, Some(view));
    });
    draw(cx);
    assert!(cx.debug_bounds("fleet-share-plain-card").is_some());
    assert!(cx.debug_bounds("fleet-share-plain-card-share").is_some());

    // Pressing Share starts `plain::share_all` directly and surfaces errors
    // (switch host keys to Skip between mouse-down and mouse-up so the card
    // stays mounted for the click, then `share_one` stops before SSH).
    let point = cx
        .debug_bounds("fleet-share-plain-card-share")
        .unwrap()
        .center();
    cx.simulate_mouse_down(point, MouseButton::Left, Default::default());
    sheprd_client::set_host_keys("deploy@build-01", sheprd_client::HostKeys::Skip);
    cx.simulate_mouse_up(point, MouseButton::Left, Default::default());
    cx.run_until_parked();
    draw(cx);
    sheprd_client::set_host_keys("deploy@build-01", sheprd_client::HostKeys::Verify);
    assert!(cx.debug_bounds("fleet-error").is_some());
    assert!(!cx.update(|_, cx| Fleet::acting(cx, "build-01")));
    assert!(ASKED.lock().unwrap().is_empty());

    // Re-add the relay (the stand-in daemon's refresh clears it) and verify
    // Not now hides the card for this visit without acting.
    cx.update(|_, cx| {
        let mut view = Fleet::view(cx).cloned().unwrap();
        view.hosts[0]
            .relays
            .push("https://relay.example.com".into());
        Fleet::set_view(cx, Some(view));
    });
    draw(cx);
    assert!(cx.debug_bounds("fleet-share-plain-card").is_some());
    click(cx, "fleet-share-plain-card-later");
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("fleet-share-plain-card").is_none());
}

#[gpui::test]
fn plain_host_share_card_skips_removed_hosts_and_marks_them_removed(cx: &mut TestAppContext) {
    let _serial = serial();
    let cx = page(cx, true);
    reach(cx, Standing::NoDaemon);
    REMOVED_HOSTS.lock().unwrap().push("gone-plain-host".into());
    cx.update(|_, cx| {
        Fleet::set_link_host(cx, "build-01", Some("gone-plain-host".into()));
        let mut view = Fleet::view(cx).cloned().unwrap();
        view.hosts[0]
            .relays
            .push("https://relay.example.com".into());
        Fleet::set_view(cx, Some(view));
    });
    draw(cx);
    assert!(cx.debug_bounds("fleet-share-plain-card-share").is_some());

    click(cx, "fleet-share-plain-card-share");
    cx.run_until_parked();
    draw(cx);
    assert_eq!(
        cx.update(|_, cx| Fleet::standing(cx, "build-01")),
        Standing::Removed
    );
    assert!(!cx.update(|_, cx| Fleet::acting(cx, "build-01")));
    assert!(cx.debug_bounds("fleet-error").is_none());
    assert!(ASKED.lock().unwrap().is_empty());
}
