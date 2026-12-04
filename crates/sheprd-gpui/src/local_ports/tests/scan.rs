use super::*;
use crate::local_ports::scan::{MAX_SOCKETS, Socket, read, sockets};
use listeners::{Listener as Bound, Process, Protocol, SocketState};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn socket(pid: u32, number: u16, bind: Bind, process: &str) -> Socket {
    Socket {
        pid,
        number,
        bind,
        process: process.into(),
    }
}

/// What the OS reports for `pid` holding `address` over `protocol`.
fn bound(pid: u32, name: &str, address: &str, protocol: Protocol, state: SocketState) -> Bound {
    Bound {
        process: Process {
            pid,
            name: name.into(),
            path: String::new(),
        },
        socket: address.parse::<SocketAddr>().unwrap(),
        protocol,
        state,
    }
}

fn listening(pid: u32, name: &str, address: &str) -> Bound {
    bound(pid, name, address, Protocol::TCP, SocketState::Listen)
}

#[test]
fn only_listening_tcp_sockets_are_kept_in_port_order() {
    let all = vec![
        listening(4343, "python3", "192.168.1.20:9000"),
        listening(4343, "python3", "0.0.0.0:8080"),
        listening(4242, "node", "127.0.0.1:3000"),
        bound(
            4242,
            "node",
            "127.0.0.1:50000",
            Protocol::TCP,
            SocketState::Established,
        ),
        bound(
            4242,
            "node",
            "0.0.0.0:5353",
            Protocol::UDP,
            SocketState::Unknown,
        ),
        bound(
            4444,
            "curl",
            "10.0.0.2:61000",
            Protocol::TCP,
            SocketState::TimeWait,
        ),
    ];
    assert_eq!(
        sockets(all),
        vec![
            socket(4242, 3000, Bind::Loopback, "node"),
            socket(4343, 8080, Bind::Any, "python3"),
            socket(
                4343,
                9000,
                Bind::Address(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))),
                "python3"
            ),
        ]
    );
}

#[test]
fn every_process_holding_one_port_is_its_own_row() {
    let all = vec![
        listening(4344, "python3", "[::]:8080"),
        listening(4343, "python3", "[::]:8080"),
    ];
    assert_eq!(
        sockets(all),
        vec![
            socket(4343, 8080, Bind::Any, "python3"),
            socket(4344, 8080, Bind::Any, "python3"),
        ]
    );
}

#[test]
fn one_process_on_ipv4_and_ipv6_is_one_row_at_its_wider_bind() {
    for all in [
        vec![
            listening(4242, "node", "127.0.0.1:3000"),
            listening(4242, "node", "[::]:3000"),
        ],
        vec![
            listening(4242, "node", "[::]:3000"),
            listening(4242, "node", "127.0.0.1:3000"),
        ],
    ] {
        assert_eq!(sockets(all), vec![socket(4242, 3000, Bind::Any, "node")]);
    }
}

#[test]
fn an_ipv4_mapped_address_binds_as_its_ipv4_one() {
    let all = vec![
        listening(4242, "node", "[::ffff:127.0.0.1]:3000"),
        listening(4242, "node", "[::ffff:192.168.1.20]:4000"),
        listening(4242, "node", "[::1]:5000"),
    ];
    assert_eq!(
        sockets(all),
        vec![
            socket(4242, 3000, Bind::Loopback, "node"),
            socket(
                4242,
                4000,
                Bind::Address(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))),
                "node"
            ),
            socket(4242, 5000, Bind::Loopback, "node"),
        ]
    );
}

#[test]
fn sockets_without_a_process_or_a_port_are_dropped() {
    let all = vec![
        listening(0, "kernel", "0.0.0.0:22"),
        listening(4242, "node", "0.0.0.0:0"),
    ];
    assert_eq!(sockets(all), Vec::new());
}

#[test]
fn a_listing_keeps_only_its_lowest_ports() {
    let extra = 50;
    let all = (1..=(MAX_SOCKETS as u16 + extra))
        .rev()
        .map(|number| listening(4242, "node", &format!("0.0.0.0:{number}")));
    let kept = sockets(all);
    assert_eq!(kept.len(), MAX_SOCKETS);
    assert_eq!(kept.first().map(|socket| socket.number), Some(1));
    assert_eq!(
        kept.last().map(|socket| socket.number),
        Some(MAX_SOCKETS as u16)
    );
}

#[test]
fn this_computer_lists_a_socket_this_process_holds() {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let number = socket.local_addr().unwrap().port();
    let sockets = read().unwrap();
    assert!(
        sockets.iter().any(|socket| socket.number == number
            && socket.pid == std::process::id()
            && socket.bind == Bind::Loopback),
        "{sockets:?}"
    );
}
