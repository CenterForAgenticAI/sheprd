use super::*;
use std::net::Ipv4Addr;

fn subnet(third: u8) -> Subnet {
    Subnet::parse(Ipv4Addr::new(192, 168, third, 0), 24).unwrap()
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn times(reached: &LocalReached) -> Vec<(Subnet, u64)> {
    let networks = reached.networks();
    networks
        .iter()
        .map(|r| (r.subnet, r.at_ms / 1_000))
        .collect()
}

#[test]
fn only_a_peer_that_may_be_local_is_looked_at_and_not_twice_at_once() {
    let reached = LocalReached::in_memory();
    let now = Instant::now();
    for elsewhere in ["127.0.0.1", "100.101.102.103", "203.0.113.7", "fd12::1"] {
        assert!(!reached.due(elsewhere.parse().unwrap(), now), "{elsewhere}");
    }
    let phone = "192.168.1.7".parse().unwrap();
    assert!(reached.due(phone, now));
    assert!(!reached.due(phone, now + CHECK_AGAIN / 2));
    assert!(reached.due(phone, now + CHECK_AGAIN));
    // Another device does not wait for it, however it is written.
    assert!(reached.due("::ffff:192.168.1.8".parse().unwrap(), now + CHECK_AGAIN));
}

#[test]
fn each_network_keeps_its_own_time_across_restarts() {
    let state = tempfile::tempdir().unwrap();
    let file = state.path().join(FILE);
    let reached = LocalReached::kept(file.clone(), 7443);
    assert!(reached.networks().is_empty());
    reached.record(subnet(1), at(100));
    reached.record(subnet(2), at(200));
    let both = [(subnet(2), 200), (subnet(1), 100)];
    assert_eq!(times(&reached), both);
    assert_eq!(times(&LocalReached::kept(file.clone(), 7443)), both);
    // The proof is for the port it was made on.
    assert!(LocalReached::kept(file.clone(), 9000).networks().is_empty());

    // Seen at once, written only now and then.
    reached.record(subnet(2), at(230));
    assert_eq!(times(&reached)[0], (subnet(2), 230));
    assert_eq!(times(&LocalReached::kept(file.clone(), 7443))[0].1, 200);
    reached.record(subnet(2), at(260));
    assert_eq!(times(&LocalReached::kept(file, 7443))[0].1, 260);
}

#[test]
fn a_damaged_file_and_many_networks_cost_only_the_oldest() {
    let state = tempfile::tempdir().unwrap();
    let file = state.path().join(FILE);
    fs::write(&file, "{").unwrap();
    let reached = LocalReached::kept(file, 7443);
    for third in 0..=MAX_NETWORKS as u8 {
        reached.record(subnet(third), at(u64::from(third) + 1));
    }
    assert_eq!(reached.networks().len(), MAX_NETWORKS);
    assert!(
        !times(&reached)
            .iter()
            .any(|(network, _)| *network == subnet(0))
    );
}
