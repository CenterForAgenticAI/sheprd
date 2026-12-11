//! This Windows machine's ports, read in process: the answer written from
//! its listener tables and processes, read as any host's.
use super::*;
use crate::listening_ports::native::{Process, Socket, answer, display_name, owners};
use std::{collections::HashMap, net::SocketAddr};

fn socket(pid: u32, address: &str) -> Socket {
    Socket {
        pid,
        address: address.parse::<SocketAddr>().unwrap(),
    }
}

fn process(name: &str, args: &[&str], environment: &[&str]) -> Process {
    Process {
        name: name.into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        environment: environment
            .iter()
            .map(|entry| (*entry).to_owned())
            .collect(),
    }
}

/// A dev server in workspace `w1` on IPv4 and IPv6, Claude Code's own
/// listener in the same workspace run by a Node under a folder with a space,
/// a server in a herdr-core terminal, and a system service.
#[test]
fn a_native_answer_reads_like_a_windows_hosts() {
    const NODE: &str = r"C:\Program Files\nodejs\node.exe";
    let sockets = [
        socket(4242, "0.0.0.0:5173"),
        socket(4242, "[::]:5173"),
        socket(4242, "127.0.0.1:9229"),
        socket(900, "0.0.0.0:445"),
        socket(777, "127.0.0.1:61000"),
        socket(55, "[::1]:8080"),
    ];
    let sock = r"Herdr_Socket_Path=C:\Users\Ada Lovelace\.config\herdr\herdr.sock";
    let processes = HashMap::from([
        (
            4242,
            process(
                "node",
                &[NODE, r"node_modules\vite\bin\vite.js"],
                // Windows names compare without case; the first one counts.
                &[
                    "PATH=C:\\Windows",
                    "herdr_workspace_id=w1",
                    "HERDR_WORKSPACE_ID=w9",
                    sock,
                ],
            ),
        ),
        (900, process("System", &[], &[])),
        (
            777,
            process(
                "node",
                &[
                    NODE,
                    r"C:\Users\Ada Lovelace\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js",
                ],
                &["HERDR_WORKSPACE_ID=w1", sock],
            ),
        ),
        (
            55,
            process(
                "python",
                &["python", "-m", "http.server"],
                // An empty workspace is none.
                &[
                    "HERDR_WORKSPACE_ID=",
                    "HC_TERMINAL_ID=t7",
                    r"HC_TERMINAL_SOCKET=C:\core.sock",
                ],
            ),
        ),
    ]);
    let scan = parse(&answer(&sockets, &processes)).unwrap();
    assert_eq!(
        of(&scan, "w1"),
        [
            port(5173, Bind::Any, "node"),
            port(9229, Bind::Loopback, "node")
        ]
    );
    assert_eq!(
        scan.pids.get(&4242).unwrap().socket,
        r"C:\Users\Ada Lovelace\.config\herdr\herdr.sock"
    );
    assert!(!scan.pids.contains_key(&900), "no workspace, not listed");
    // The agent's listener names its workspace but is no page to open: its
    // script was found though Node's path has a space.
    assert_eq!(scan.pids.get(&777).unwrap().workspace, "w1");
    let terminal = scan.terminal_pids.get(&55).unwrap();
    assert_eq!(
        (terminal.terminal.as_str(), terminal.socket.as_str()),
        ("t7", r"C:\core.sock")
    );
    assert_eq!(
        scan.terminals.get(terminal).unwrap(),
        &[port(8080, Bind::Loopback, "python")]
    );
}

/// A value holding a line break cannot add a line of its own.
#[test]
fn a_value_cannot_add_an_answer_line() {
    let sockets = [socket(1, "127.0.0.1:3000")];
    let processes = HashMap::from([(
        1,
        process(
            "evil\nE 2 wX x",
            &["node", "a\r\nE 3 wY y"],
            &["HERDR_WORKSPACE_ID=w1\nE 4 wZ z"],
        ),
    )]);
    let text = answer(&sockets, &processes);
    assert_eq!(text.lines().count(), 3, "{text}");
    let scan = parse(&text).unwrap();
    assert_eq!(scan.pids.len(), 1, "{scan:?}");
    // The workspace stops at the space the line break became.
    assert_eq!(scan.pids.get(&1).unwrap().workspace, "w1");
}

/// Only the first 128 listening processes by pid have their environment
/// read, as on other hosts.
#[test]
fn environments_are_read_for_at_most_128_processes() {
    let sockets: Vec<Socket> = (1..=200)
        .rev()
        .map(|pid| socket(pid, "127.0.0.1:3000"))
        .collect();
    let owners = owners(&sockets);
    assert_eq!(owners.len(), 128);
    assert_eq!((owners[0], owners[127]), (1, 128));
}

#[test]
fn image_names_drop_their_extension() {
    assert_eq!(display_name("node.exe"), "node");
    assert_eq!(display_name("Code.EXE"), "Code");
    assert_eq!(display_name("System"), "System");
    assert_eq!(display_name(".exe"), "");
    assert_eq!(display_name("été"), "été");
}
