use super::*;
use if_addrs::{IfAddr, IfOperStatus, Ifv4Addr, Ifv6Addr};
use std::net::{Ipv4Addr, Ipv6Addr};

fn iface_v4(name: &str, index: u32, ip: Ipv4Addr, oper_status: IfOperStatus) -> Interface {
    Interface {
        name: name.to_owned(),
        addr: IfAddr::V4(Ifv4Addr {
            ip,
            netmask: Ipv4Addr::new(255, 255, 255, 0),
            prefixlen: 24,
            broadcast: None,
        }),
        index: Some(index),
        oper_status,
        is_p2p: false,
    }
}

fn iface_v6(name: &str, index: u32, ip: Ipv6Addr, oper_status: IfOperStatus) -> Interface {
    Interface {
        name: name.to_owned(),
        addr: IfAddr::V6(Ifv6Addr {
            ip,
            netmask: Ipv6Addr::new(0xffff, 0xffff, 0xffff, 0xffff, 0, 0, 0, 0),
            prefixlen: 64,
            broadcast: None,
        }),
        index: Some(index),
        oper_status,
        is_p2p: false,
    }
}

fn loopback_v4() -> Interface {
    iface_v4("lo", 1, Ipv4Addr::LOCALHOST, IfOperStatus::Up)
}

fn loopback_v6() -> Interface {
    iface_v6("lo", 1, Ipv6Addr::LOCALHOST, IfOperStatus::Up)
}

fn nlmsg(nlmsg_type: u16, payload: &[u8]) -> Vec<u8> {
    let total_len = NLMSG_HDRLEN + payload.len();
    let aligned_len = align4(total_len).unwrap_or(total_len);
    let mut out = vec![0u8; aligned_len];
    out[0..4].copy_from_slice(&(total_len as u32).to_ne_bytes());
    out[4..6].copy_from_slice(&nlmsg_type.to_ne_bytes());
    out[NLMSG_HDRLEN..total_len].copy_from_slice(payload);
    out
}

fn link_msg(nlmsg_type: u16, ifi_index: u32, ifi_flags: u32) -> Vec<u8> {
    let mut payload = vec![0u8; IFINFOMSG_LEN];
    payload[4..8].copy_from_slice(&ifi_index.to_ne_bytes());
    payload[8..12].copy_from_slice(&ifi_flags.to_ne_bytes());
    nlmsg(nlmsg_type, &payload)
}

fn addr_msg(nlmsg_type: u16, ifa_scope: u8, ifa_index: u32) -> Vec<u8> {
    let mut payload = vec![0u8; IFADDRMSG_LEN];
    payload[3] = ifa_scope;
    payload[4..8].copy_from_slice(&ifa_index.to_ne_bytes());
    nlmsg(nlmsg_type, &payload)
}

fn rtattr_u32(rta_type: u16, value: u32) -> Vec<u8> {
    let mut out = vec![0u8; 8];
    out[0..2].copy_from_slice(&(8u16).to_ne_bytes());
    out[2..4].copy_from_slice(&rta_type.to_ne_bytes());
    out[4..8].copy_from_slice(&value.to_ne_bytes());
    out
}

fn route_msg(
    nlmsg_type: u16,
    rtm_table: u8,
    rtm_scope: u8,
    rtm_type: u8,
    rtm_flags: u32,
    attrs: &[u8],
) -> Vec<u8> {
    let mut payload = vec![0u8; RTMSG_LEN + attrs.len()];
    payload[4] = rtm_table;
    payload[6] = rtm_scope;
    payload[7] = rtm_type;
    payload[8..12].copy_from_slice(&rtm_flags.to_ne_bytes());
    payload[RTMSG_LEN..].copy_from_slice(attrs);
    nlmsg(nlmsg_type, &payload)
}

#[test]
fn offline_to_online_increments_restored() {
    let mut tracker = NetworkTracker::new();
    let offline = NetworkSnapshot::from_interfaces(&[loopback_v4(), loopback_v6()]);
    let wifi = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up),
    ]);

    assert_eq!(tracker.observe(offline.clone(), false), None);
    assert_eq!(
        tracker.observe(wifi.clone(), false),
        Some(ChangeKind::Restored)
    );
    // Dropping back offline does not count as a recovery trigger.
    assert_eq!(tracker.observe(offline, false), None);
    // Coming back online again counts as restored.
    assert_eq!(tracker.observe(wifi, false), Some(ChangeKind::Restored));
}

#[test]
fn online_to_changed_online_increments_changed() {
    let mut tracker = NetworkTracker::new();
    let wifi = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up),
    ]);
    let wifi_and_vpn = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up),
        iface_v4(
            "tailscale0",
            6,
            Ipv4Addr::new(100, 99, 80, 46),
            IfOperStatus::Up,
        ),
    ]);
    let ethernet = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
    ]);

    // First observation establishes baseline without triggering.
    assert_eq!(tracker.observe(wifi.clone(), false), None);
    // VPN coming up while already online counts as changed.
    assert_eq!(
        tracker.observe(wifi_and_vpn, false),
        Some(ChangeKind::Changed)
    );
    // VPN going down while still online counts as changed.
    assert_eq!(
        tracker.observe(wifi.clone(), false),
        Some(ChangeKind::Changed)
    );
    // Switching from Wi-Fi to Ethernet counts as changed.
    assert_eq!(
        tracker.observe(ethernet.clone(), false),
        Some(ChangeKind::Changed)
    );
    // Route change with identical interface addresses still counts as changed.
    assert_eq!(
        tracker.observe(ethernet.clone(), true),
        Some(ChangeKind::Changed)
    );
    // Identical interface snapshot without a route change is ignored.
    assert_eq!(tracker.observe(ethernet, false), None);
}

#[test]
fn loopback_down_and_link_local_interfaces_are_ignored() {
    let mut tracker = NetworkTracker::new();
    let only_noise = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        loopback_v6(),
        iface_v4("lo", 1, Ipv4Addr::new(10, 255, 255, 1), IfOperStatus::Up),
        iface_v4(
            "virbr0",
            5,
            Ipv4Addr::new(192, 168, 122, 1),
            IfOperStatus::Unknown,
        ),
        iface_v4("eth0", 2, Ipv4Addr::new(169, 254, 1, 2), IfOperStatus::Up),
        iface_v6(
            "wlan0",
            3,
            Ipv6Addr::new(0xfe80, 0, 0, 0, 1, 2, 3, 4),
            IfOperStatus::Up,
        ),
    ]);
    assert!(!only_noise.is_usable());
    assert!(only_noise.loopback_indices.contains(&1));

    assert_eq!(tracker.observe(only_noise.clone(), false), None);
    // Adding another loopback address or link-local address stays offline.
    let more_noise = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("lo", 1, Ipv4Addr::new(127, 0, 0, 2), IfOperStatus::Up),
        iface_v4(
            "virbr0",
            5,
            Ipv4Addr::new(192, 168, 122, 1),
            IfOperStatus::Down,
        ),
    ]);
    assert_eq!(tracker.observe(more_noise, true), None);

    // Loopback-only churn while already online is ignored too.
    let online = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
    ]);
    let online_with_extra_lo = NetworkSnapshot::from_interfaces(&[
        loopback_v4(),
        iface_v4("lo", 1, Ipv4Addr::new(127, 0, 0, 2), IfOperStatus::Up),
        iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
    ]);
    assert_eq!(tracker.observe(online, false), Some(ChangeKind::Restored));
    assert_eq!(tracker.observe(online_with_extra_lo, false), None);
}

#[test]
fn netlink_classifier_ignores_loopback_and_local_noise() {
    let loopback = BTreeSet::from([1u32]);

    assert_eq!(
        classify_netlink_packet(&link_msg(RTM_NEWLINK, 1, IFF_LOOPBACK), &loopback),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(&link_msg(RTM_NEWLINK, 1, 0), &loopback),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(&addr_msg(RTM_NEWADDR, RT_SCOPE_HOST, 2), &loopback),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(&addr_msg(RTM_NEWADDR, 0, 1), &loopback),
        NetlinkSignal::Ignore
    );
    // Local table, non-unicast, cloned, and loopback-oif routes are ignored.
    assert_eq!(
        classify_netlink_packet(
            &route_msg(RTM_NEWROUTE, RT_TABLE_LOCAL, 0, RTN_UNICAST, 0, &[]),
            &loopback
        ),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(
            &route_msg(
                RTM_NEWROUTE,
                0,
                0,
                RTN_UNICAST,
                0,
                &rtattr_u32(RTA_TABLE, u32::from(RT_TABLE_LOCAL))
            ),
            &loopback
        ),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(&route_msg(RTM_NEWROUTE, 254, 0, 2, 0, &[]), &loopback),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(
            &route_msg(RTM_NEWROUTE, 254, 0, RTN_UNICAST, RTM_F_CLONED, &[]),
            &loopback
        ),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(
            &route_msg(
                RTM_NEWROUTE,
                254,
                0,
                RTN_UNICAST,
                0,
                &rtattr_u32(RTA_OIF, 1)
            ),
            &loopback
        ),
        NetlinkSignal::Ignore
    );
}

#[test]
fn netlink_classifier_detects_non_loopback_link_addr_and_route_events() {
    let loopback = BTreeSet::from([1u32]);

    assert_eq!(
        classify_netlink_packet(&link_msg(RTM_NEWLINK, 2, 0), &loopback),
        NetlinkSignal::InterfaceOrAddress
    );
    assert_eq!(
        classify_netlink_packet(&addr_msg(RTM_NEWADDR, 0, 2), &loopback),
        NetlinkSignal::InterfaceOrAddress
    );
    assert_eq!(
        classify_netlink_packet(
            &route_msg(
                RTM_NEWROUTE,
                254,
                0,
                RTN_UNICAST,
                0,
                &rtattr_u32(RTA_OIF, 2)
            ),
            &loopback
        ),
        NetlinkSignal::Route
    );
    // Multi-message datagram keeps the strongest signal.
    let mut combined = link_msg(RTM_NEWLINK, 1, IFF_LOOPBACK);
    combined.extend_from_slice(&addr_msg(RTM_NEWADDR, 0, 2));
    combined.extend_from_slice(&route_msg(
        RTM_DELROUTE,
        52,
        0,
        RTN_UNICAST,
        0,
        &rtattr_u32(RTA_OIF, 6),
    ));
    assert_eq!(
        classify_netlink_packet(&combined, &loopback),
        NetlinkSignal::Route
    );
}

#[test]
fn netlink_classifier_handles_malformed_and_truncated_frames() {
    let loopback = BTreeSet::from([1u32]);

    assert_eq!(
        classify_netlink_packet(&[], &loopback),
        NetlinkSignal::Ignore
    );
    assert_eq!(
        classify_netlink_packet(&[0u8; 8], &loopback),
        NetlinkSignal::Ignore
    );
    // Zero nlmsg_len must terminate instead of looping forever.
    assert_eq!(
        classify_netlink_packet(&[0u8; 32], &loopback),
        NetlinkSignal::Ignore
    );
    // Truncated route message with length exceeding buffer still parses header safely.
    let mut truncated = route_msg(
        RTM_NEWROUTE,
        254,
        0,
        RTN_UNICAST,
        0,
        &rtattr_u32(RTA_OIF, 2),
    );
    let original_len = truncated.len() as u32;
    truncated[0..4].copy_from_slice(&(original_len + 1024).to_ne_bytes());
    assert_eq!(
        classify_netlink_packet(&truncated, &loopback),
        NetlinkSignal::Route
    );
}
