//! A host too busy to answer over the local network is waited for there: its
//! other routes lead to the same busy machine.

use super::*;
use crate::endpoint::Endpoint;
use sheprd_client::{ClientEvent, ConnectTarget, SshFailure};

const ALIAS: &str = "framework";

fn endpoint(target: &str) -> Endpoint {
    let mut endpoint = Endpoint::new(
        "ssh:box".into(),
        "Box".into(),
        ConnectTarget::Ssh {
            target: target.into(),
            session: "default".into(),
        },
        true,
    );
    let mut routes = HostRoutes::new(target);
    routes.add_discovered(RELAY.into(), RouteKind::Relay, RouteSource::Fleet);
    endpoint.routes = Some(routes);
    endpoint
}

fn routes(endpoint: &mut Endpoint) -> &mut HostRoutes {
    endpoint.routes.as_mut().unwrap()
}

fn read(routes: &mut HostRoutes, target: &str, reading: RouteProbe, now: Instant) {
    let result = |target: &str, probe| ProbeResult {
        target: target.into(),
        probe,
        detail: None,
    };
    let relay = RouteProbe::Reachable { rtt_ms: 45 };
    routes.apply_probe(vec![result(target, reading), result(RELAY, relay)], now);
}

/// Ends the connection for `failure`, as the worker reports it.
fn drop_link(endpoint: &mut Endpoint, failure: SshFailure) {
    endpoint.route_failed = true;
    endpoint
        .connection
        .inbox
        .lock()
        .unwrap()
        .apply(ClientEvent::Disconnected {
            reason: failure.to_string(),
            ssh: Some(failure),
        });
    endpoint.poll(Instant::now());
}

#[test]
fn a_host_still_on_the_local_network_is_waited_for_there() {
    let now = Instant::now();
    let mut endpoint = endpoint(LAN);
    // However often it drops, as long as each check finds the host.
    for reading in [
        RouteProbe::Busy,
        RouteProbe::Busy,
        RouteProbe::Reachable { rtt_ms: 900 },
        RouteProbe::Busy,
    ] {
        drop_link(&mut endpoint, SshFailure::Unreachable);
        let routes = routes(&mut endpoint);
        assert_eq!(routes.active, LAN);
        assert_eq!(routes.last_probed, None, "checked again at once");
        read(routes, LAN, reading, now);
        assert_eq!(routes.choose_route(false, now), None);
    }
}

#[test]
fn a_host_gone_from_the_local_network_moves_to_the_relay() {
    let now = Instant::now();
    let mut endpoint = endpoint(LAN);
    drop_link(&mut endpoint, SshFailure::Unreachable);
    let routes = routes(&mut endpoint);
    read(routes, LAN, RouteProbe::Unreachable, now);
    assert_eq!(routes.choose_route(false, now).as_deref(), Some(RELAY));
    let local = routes.active_entry().unwrap();
    assert!(!local.eligible(now), "the failure counts after all");
}

#[test]
fn without_a_check_the_second_failure_moves_on() {
    let mut endpoint = endpoint(LAN);
    drop_link(&mut endpoint, SshFailure::Unreachable);
    assert_eq!(routes(&mut endpoint).active, LAN);
    drop_link(&mut endpoint, SshFailure::Unreachable);
    assert_eq!(routes(&mut endpoint).active, RELAY);
}

#[test]
fn a_refused_login_leaves_the_local_route_at_once() {
    let mut endpoint = endpoint(LAN);
    drop_link(&mut endpoint, SshFailure::Auth);
    assert_eq!(routes(&mut endpoint).active, RELAY);
}

#[test]
fn an_alias_is_waited_for_only_while_it_means_a_local_address() {
    let now = Instant::now();
    for (local, expected) in [(true, ALIAS), (false, RELAY)] {
        let mut endpoint = endpoint(ALIAS);
        let known = local.then(|| ALIAS.to_owned());
        routes(&mut endpoint).note_local(known.as_slice());
        read(routes(&mut endpoint), ALIAS, RouteProbe::Busy, now);
        drop_link(&mut endpoint, SshFailure::Unreachable);
        assert_eq!(routes(&mut endpoint).active, expected);
    }
}

#[test]
fn a_busy_local_route_is_taken_only_while_nothing_works() {
    let now = Instant::now();
    let mut routes = HostRoutes::new(LAN);
    routes.add_discovered(RELAY.into(), RouteKind::Relay, RouteSource::Fleet);
    routes.active = RELAY.into();
    for _ in 0..=STEADY_PROBES {
        read(&mut routes, LAN, RouteProbe::Busy, now);
        assert_eq!(routes.choose_route(true, now), None, "the relay holds");
    }
    assert_eq!(routes.choose_route(false, now).as_deref(), Some(LAN));
}

#[test]
fn a_check_begun_before_the_failure_does_not_settle_it() {
    let now = Instant::now();
    let mut endpoint = endpoint(LAN);
    routes(&mut endpoint).mark_probing();
    drop_link(&mut endpoint, SshFailure::Unreachable);
    let routes = routes(&mut endpoint);
    read(routes, LAN, RouteProbe::Unreachable, now);
    assert_eq!(routes.choose_route(false, now), None, "still held");
    assert_eq!(routes.last_probed, None, "a new check is due");

    routes.mark_probing();
    read(routes, LAN, RouteProbe::Unreachable, now);
    assert_eq!(routes.choose_route(false, now).as_deref(), Some(RELAY));
}
