use super::{netlink::*, *};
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

fn default_v4_route(oif: u32, gateway: Ipv4Addr, priority: u32) -> UsableRoute {
    UsableRoute {
        family: AF_INET,
        dst_len: 0,
        dst: None,
        table: 254,
        oif,
        gateway: Some(IpAddr::V4(gateway)),
        priority,
    }
}

fn subnet_v4_route(oif: u32, dst: Ipv4Addr, dst_len: u8) -> UsableRoute {
    UsableRoute {
        family: AF_INET,
        dst_len,
        dst: Some(IpAddr::V4(dst)),
        table: 254,
        oif,
        gateway: None,
        priority: 100,
    }
}

fn nlmsg_with_flags(nlmsg_type: u16, flags: u16, payload: &[u8]) -> Vec<u8> {
    let total_len = NLMSG_HDRLEN + payload.len();
    let aligned_len = align4(total_len).unwrap_or(total_len);
    let mut out = vec![0u8; aligned_len];
    out[0..4].copy_from_slice(&(total_len as u32).to_ne_bytes());
    out[4..6].copy_from_slice(&nlmsg_type.to_ne_bytes());
    out[6..8].copy_from_slice(&flags.to_ne_bytes());
    out[NLMSG_HDRLEN..total_len].copy_from_slice(payload);
    out
}

fn nlmsg(nlmsg_type: u16, payload: &[u8]) -> Vec<u8> {
    nlmsg_with_flags(nlmsg_type, 0, payload)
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

fn rtattr(rta_type: u16, data: &[u8]) -> Vec<u8> {
    let total_len = RTATTR_HDRLEN + data.len();
    let aligned_len = align4(total_len).unwrap_or(total_len);
    let mut out = vec![0u8; aligned_len];
    out[0..2].copy_from_slice(&(total_len as u16).to_ne_bytes());
    out[2..4].copy_from_slice(&rta_type.to_ne_bytes());
    out[RTATTR_HDRLEN..total_len].copy_from_slice(data);
    out
}

fn rtattr_u32(rta_type: u16, value: u32) -> Vec<u8> {
    rtattr(rta_type, &value.to_ne_bytes())
}

fn rtnexthop(flags: u8, ifindex: i32, nested_attrs: &[u8]) -> Vec<u8> {
    let total_len = RTNEXTHOP_LEN + nested_attrs.len();
    let aligned_len = align4(total_len).unwrap_or(total_len);
    let mut out = vec![0u8; aligned_len];
    out[0..2].copy_from_slice(&(total_len as u16).to_ne_bytes());
    out[2] = flags;
    out[4..8].copy_from_slice(&ifindex.to_ne_bytes());
    out[RTNEXTHOP_LEN..total_len].copy_from_slice(nested_attrs);
    out
}

#[allow(clippy::too_many_arguments)]
fn route_msg_full(
    nlmsg_type: u16,
    nlmsg_flags: u16,
    family: u8,
    dst_len: u8,
    rtm_table: u8,
    rtm_scope: u8,
    rtm_type: u8,
    rtm_flags: u32,
    attrs: &[u8],
) -> Vec<u8> {
    let mut payload = vec![0u8; RTMSG_LEN + attrs.len()];
    payload[0] = family;
    payload[1] = dst_len;
    payload[4] = rtm_table;
    payload[6] = rtm_scope;
    payload[7] = rtm_type;
    payload[8..12].copy_from_slice(&rtm_flags.to_ne_bytes());
    payload[RTMSG_LEN..].copy_from_slice(attrs);
    nlmsg_with_flags(nlmsg_type, nlmsg_flags, &payload)
}

fn route_msg(
    nlmsg_type: u16,
    rtm_table: u8,
    rtm_scope: u8,
    rtm_type: u8,
    rtm_flags: u32,
    attrs: &[u8],
) -> Vec<u8> {
    route_msg_full(
        nlmsg_type, 0, AF_INET, 0, rtm_table, rtm_scope, rtm_type, rtm_flags, attrs,
    )
}

#[test]
fn offline_to_online_increments_restored() {
    let mut tracker = NetworkTracker::new();
    let offline =
        NetworkSnapshot::from_interfaces_and_routes(&[loopback_v4(), loopback_v6()], Some(&[]));
    let wifi = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up),
        ],
        Some(&[default_v4_route(3, Ipv4Addr::new(192, 168, 1, 1), 600)]),
    );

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
fn private_lan_without_default_route_recovers_on_restore_and_route_changes() {
    let mut tracker = NetworkTracker::new();
    let offline = NetworkSnapshot::from_interfaces_and_routes(&[loopback_v4()], Some(&[]));
    let lan_ifaces = [
        loopback_v4(),
        iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
    ];
    let lan_subnet = subnet_v4_route(2, Ipv4Addr::new(10, 0, 0, 0), 24);
    let lan_static = UsableRoute {
        family: AF_INET,
        dst_len: 24,
        dst: Some(IpAddr::V4(Ipv4Addr::new(10, 100, 30, 0))),
        table: 254,
        oif: 2,
        gateway: Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))),
        priority: 100,
    };

    let lan_online = NetworkSnapshot::from_interfaces_and_routes(
        &lan_ifaces,
        Some(std::slice::from_ref(&lan_subnet)),
    );
    let lan_expanded =
        NetworkSnapshot::from_interfaces_and_routes(&lan_ifaces, Some(&[lan_subnet, lan_static]));

    assert!(lan_online.is_usable());
    assert!(!lan_online.has_default_route());

    assert_eq!(tracker.observe(offline.clone(), false), None);
    // Reconnecting a private LAN with only a subnet route must restore retries.
    assert_eq!(
        tracker.observe(lan_online.clone(), false),
        Some(ChangeKind::Restored)
    );
    // Adding or changing a route on the private LAN probes live connections.
    assert_eq!(
        tracker.observe(lan_expanded, true),
        Some(ChangeKind::Changed)
    );
    // Disconnecting the LAN transitions offline without incrementing counters.
    assert_eq!(tracker.observe(offline, false), None);
    // Reconnecting restores again.
    assert_eq!(
        tracker.observe(lan_online, false),
        Some(ChangeKind::Restored)
    );
}

#[test]
fn default_route_removal_and_restoration_with_unchanged_addresses_increments_restored() {
    let mut tracker = NetworkTracker::new();
    let ifaces = [
        loopback_v4(),
        iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
    ];
    let subnet = subnet_v4_route(2, Ipv4Addr::new(10, 0, 0, 0), 24);
    let default = default_v4_route(2, Ipv4Addr::new(10, 0, 0, 1), 100);
    let with_default =
        NetworkSnapshot::from_interfaces_and_routes(&ifaces, Some(&[subnet.clone(), default]));
    let without_default = NetworkSnapshot::from_interfaces_and_routes(&ifaces, Some(&[subnet]));

    assert!(with_default.has_default_route());
    assert!(!without_default.has_default_route());

    assert_eq!(tracker.observe(with_default.clone(), false), None);
    // Default route disappears while eth0 keeps its address and subnet route: no recovery.
    assert_eq!(tracker.observe(without_default, true), None);
    // Default route returns while addresses never changed: must count as restored.
    assert_eq!(
        tracker.observe(with_default, true),
        Some(ChangeKind::Restored)
    );
}

#[test]
fn active_local_bridge_during_wifi_outage_does_not_block_restored() {
    let mut tracker = NetworkTracker::new();
    let docker = iface_v4("docker0", 4, Ipv4Addr::new(172, 17, 0, 1), IfOperStatus::Up);
    let wifi = iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up);
    let docker_route = subnet_v4_route(4, Ipv4Addr::new(172, 17, 0, 0), 16);
    let wifi_route = default_v4_route(3, Ipv4Addr::new(192, 168, 1, 1), 600);

    let online = NetworkSnapshot::from_interfaces_and_routes(
        &[loopback_v4(), docker.clone(), wifi],
        Some(&[docker_route.clone(), wifi_route]),
    );
    // Wi-Fi drops and default route disappears, while docker0 keeps its IP and /16 route.
    let bridge_only = NetworkSnapshot::from_interfaces_and_routes(
        &[loopback_v4(), docker],
        Some(&[docker_route]),
    );

    assert!(online.has_default_route());
    assert!(!bridge_only.has_default_route());

    assert_eq!(tracker.observe(online.clone(), false), None);
    assert_eq!(tracker.observe(bridge_only, true), None);
    assert_eq!(tracker.observe(online, true), Some(ChangeKind::Restored));
}

#[test]
fn online_to_changed_online_increments_changed() {
    let mut tracker = NetworkTracker::new();
    let wifi_route = default_v4_route(3, Ipv4Addr::new(192, 168, 1, 1), 600);
    let eth_route = default_v4_route(2, Ipv4Addr::new(10, 0, 0, 1), 100);

    let wifi = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up),
        ],
        Some(std::slice::from_ref(&wifi_route)),
    );
    let wifi_and_vpn = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("wlan0", 3, Ipv4Addr::new(192, 168, 1, 42), IfOperStatus::Up),
            iface_v4(
                "tailscale0",
                6,
                Ipv4Addr::new(100, 99, 80, 46),
                IfOperStatus::Up,
            ),
        ],
        Some(std::slice::from_ref(&wifi_route)),
    );
    let ethernet = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
        ],
        Some(&[eth_route]),
    );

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
    // Non-default route change with identical interface addresses counts as changed.
    assert_eq!(
        tracker.observe(ethernet.clone(), true),
        Some(ChangeKind::Changed)
    );
    // Identical interface and route snapshot without a route signal is ignored.
    assert_eq!(tracker.observe(ethernet, false), None);
}

#[test]
fn loopback_down_and_link_local_interfaces_are_ignored() {
    let mut tracker = NetworkTracker::new();
    let only_noise = NetworkSnapshot::from_interfaces_and_routes(
        &[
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
        ],
        Some(&[
            default_v4_route(1, Ipv4Addr::LOCALHOST, 100),
            default_v4_route(5, Ipv4Addr::new(192, 168, 122, 1), 100),
            default_v4_route(2, Ipv4Addr::new(169, 254, 1, 1), 100),
        ]),
    );
    assert!(!only_noise.is_usable());
    assert!(only_noise.loopback_indices.contains(&1));

    assert_eq!(tracker.observe(only_noise, false), None);
    // Adding another loopback address or down interface stays offline.
    let more_noise = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("lo", 1, Ipv4Addr::new(127, 0, 0, 2), IfOperStatus::Up),
            iface_v4(
                "virbr0",
                5,
                Ipv4Addr::new(192, 168, 122, 1),
                IfOperStatus::Down,
            ),
        ],
        Some(&[]),
    );
    assert_eq!(tracker.observe(more_noise, true), None);

    // Loopback-only churn while already online is ignored too.
    let eth_route = default_v4_route(2, Ipv4Addr::new(10, 0, 0, 1), 100);
    let online = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
        ],
        Some(std::slice::from_ref(&eth_route)),
    );
    let online_with_extra_lo = NetworkSnapshot::from_interfaces_and_routes(
        &[
            loopback_v4(),
            iface_v4("lo", 1, Ipv4Addr::new(127, 0, 0, 2), IfOperStatus::Up),
            iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
        ],
        Some(&[eth_route]),
    );
    assert_eq!(tracker.observe(online, false), Some(ChangeKind::Restored));
    assert_eq!(tracker.observe(online_with_extra_lo, false), None);
}

#[test]
fn route_family_must_match_interface_address_family() {
    let ifaces = [
        loopback_v4(),
        iface_v4("eth0", 2, Ipv4Addr::new(10, 0, 0, 18), IfOperStatus::Up),
    ];
    let v6_only_route = UsableRoute {
        family: AF_INET6,
        dst_len: 0,
        dst: None,
        table: 254,
        oif: 2,
        gateway: Some(IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1))),
        priority: 100,
    };
    let snapshot = NetworkSnapshot::from_interfaces_and_routes(&ifaces, Some(&[v6_only_route]));
    assert!(!snapshot.is_usable());

    // Fallback when routes are unavailable (`None`) still uses address presence.
    let fallback = NetworkSnapshot::from_interfaces_and_routes(&ifaces, None);
    assert!(fallback.is_usable());
}

#[test]
fn retry_schedule_retries_bounded_times_and_preserves_route_signal() {
    let mut retries = RetrySchedule::default();
    assert!(!retries.is_pending());
    assert_eq!(retries.on_timeout(), None);

    // First failure arms bounded retries and records route_changed.
    retries.record_failure(true);
    assert!(retries.is_pending());
    assert!(retries.merge_route_changed(false));

    // Timeouts consume retries up to MAX_REFRESH_RETRIES, then stop.
    for _ in 0..MAX_REFRESH_RETRIES {
        assert_eq!(retries.on_timeout(), Some(true));
    }
    assert!(!retries.is_pending());
    assert_eq!(retries.on_timeout(), None);
    assert!(!retries.merge_route_changed(false));

    // A successful refresh clears remaining retries immediately.
    retries.record_failure(false);
    assert!(retries.is_pending());
    retries.record_success();
    assert!(!retries.is_pending());
    assert_eq!(retries.on_timeout(), None);
}

#[test]
fn route_dump_parser_extracts_default_split_default_multipath_and_subnet_routes() {
    let loopback = BTreeSet::from([1u32]);

    // IPv4 default route on eth0 (oif 2).
    let mut attrs_v4 = rtattr_u32(RTA_OIF, 2);
    attrs_v4.extend_from_slice(&rtattr(RTA_GATEWAY, &[10, 0, 0, 1]));
    attrs_v4.extend_from_slice(&rtattr_u32(RTA_PRIORITY, 100));
    let mut packet = route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET,
        0,
        254,
        0,
        RTN_UNICAST,
        0,
        &attrs_v4,
    );

    // Split-tunnel VPN default 128.0.0.0/1 on wg0 (oif 7) in custom table 51820.
    let mut attrs_split = rtattr_u32(RTA_TABLE, 51820);
    attrs_split.extend_from_slice(&rtattr(RTA_DST, &[128, 0, 0, 0]));
    attrs_split.extend_from_slice(&rtattr_u32(RTA_OIF, 7));
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET,
        1,
        0,
        0,
        RTN_UNICAST,
        0,
        &attrs_split,
    ));

    // ECMP multipath IPv6 default route: one linkdown nexthop (ignored) + one live nexthop.
    let gw6 = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
    let mut nh_bytes = rtnexthop(
        RTNH_F_LINKDOWN as u8,
        2,
        &rtattr(RTA_GATEWAY, &gw6.octets()),
    );
    nh_bytes.extend_from_slice(&rtnexthop(0, 3, &rtattr(RTA_GATEWAY, &gw6.octets())));
    let attrs_mp = rtattr(RTA_MULTIPATH, &nh_bytes);
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET6,
        0,
        254,
        0,
        RTN_UNICAST,
        0,
        &attrs_mp,
    ));

    // Usable private LAN subnet route 10.0.0.0/24 on eth0 (oif 2).
    let mut attrs_lan = rtattr(RTA_DST, &[10, 0, 0, 0]);
    attrs_lan.extend_from_slice(&rtattr_u32(RTA_OIF, 2));
    attrs_lan.extend_from_slice(&rtattr_u32(RTA_PRIORITY, 100));
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET,
        24,
        254,
        253,
        RTN_UNICAST,
        0,
        &attrs_lan,
    ));

    // Ignored routes: link-local fe80::/64, linkdown default, local table, loopback oif.
    let mut attrs_ll = rtattr(
        RTA_DST,
        &Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0).octets(),
    );
    attrs_ll.extend_from_slice(&rtattr_u32(RTA_OIF, 2));
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET6,
        64,
        254,
        0,
        RTN_UNICAST,
        0,
        &attrs_ll,
    ));
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET,
        0,
        254,
        0,
        RTN_UNICAST,
        RTNH_F_LINKDOWN,
        &rtattr_u32(RTA_OIF, 2),
    ));
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET,
        0,
        RT_TABLE_LOCAL,
        0,
        RTN_UNICAST,
        0,
        &rtattr_u32(RTA_OIF, 2),
    ));
    packet.extend_from_slice(&route_msg_full(
        RTM_NEWROUTE,
        0,
        AF_INET,
        0,
        254,
        0,
        RTN_UNICAST,
        0,
        &rtattr_u32(RTA_OIF, 1),
    ));
    packet.extend_from_slice(&nlmsg_with_flags(NLMSG_DONE, NLM_F_DUMP_INTR, &[]));

    let mut batch = RouteBatch::default();
    let step = parse_route_dump_packet(&packet, &loopback, &mut batch);
    assert_eq!(step, RouteDumpStep::Done { dump_intr: true });
    let routes = batch.into_vec();
    assert_eq!(routes.len(), 4);
    assert_eq!(
        routes[0],
        default_v4_route(2, Ipv4Addr::new(10, 0, 0, 1), 100)
    );
    assert_eq!(
        routes[1],
        UsableRoute {
            family: AF_INET,
            dst_len: 1,
            dst: Some(IpAddr::V4(Ipv4Addr::new(128, 0, 0, 0))),
            table: 51820,
            oif: 7,
            gateway: None,
            priority: 0,
        }
    );
    assert_eq!(
        routes[2],
        UsableRoute {
            family: AF_INET6,
            dst_len: 0,
            dst: None,
            table: 254,
            oif: 3,
            gateway: Some(IpAddr::V6(gw6)),
            priority: 0,
        }
    );
    assert_eq!(
        routes[3],
        subnet_v4_route(2, Ipv4Addr::new(10, 0, 0, 0), 24)
    );

    // NLMSG_ERROR returns typed errno cleanly.
    let err_payload = (-1i32).to_ne_bytes();
    let mut err_batch = RouteBatch::default();
    assert_eq!(
        parse_route_dump_packet(&nlmsg(NLMSG_ERROR, &err_payload), &loopback, &mut err_batch),
        RouteDumpStep::Error(Errno::EPERM)
    );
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
