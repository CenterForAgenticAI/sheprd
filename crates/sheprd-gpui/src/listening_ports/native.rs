//! This Windows machine's listening ports, read inside this process: the TCP
//! listener tables from `GetExtendedTcpTable`, and each listener's name,
//! command line, and environment through `sysinfo`. A scan starts no other
//! program. The script a Windows SSH host runs (`windows`) starts
//! `powershell.exe -EncodedCommand` and compiles a reader of other
//! processes' memory; started every few seconds on this machine, endpoint
//! protection such as Symantec's SONAR took that PowerShell for a
//! compromised one, blocked it, and the scanner started it again (#1830).
//!
//! The answer is written in the lines [`super::parse`] reads from every host,
//! so this machine's listeners are bounded, checked, and given workspaces as
//! any host's are. As there, a process's environment can be read only when
//! it is this user's, so other users' listeners name no workspace and are
//! dropped.

use std::{collections::HashMap, fmt::Write as _, net::SocketAddr};

/// Listening sockets written per answer, as many as a host's answer may
/// list.
const MAX_SOCKETS: usize = 1024;
/// Processes whose environment and command line are read per scan, as on
/// other hosts.
const MAX_PROCESSES: usize = 128;
/// Command-line characters written per process, as on other hosts.
const MAX_COMMAND: usize = 1024;

/// One listening socket and the process holding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Socket {
    pub pid: u32,
    pub address: SocketAddr,
}

/// What is read of a listening process.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Process {
    /// Its image name without `.exe`, as a Windows host's answer names it.
    pub name: String,
    /// Its arguments, the program first; empty unless it is one of
    /// [`owners`].
    pub args: Vec<String>,
    /// Its `NAME=value` entries; empty unless it is one of [`owners`].
    pub environment: Vec<String>,
}

/// The processes whose environment names their workspace: the first
/// [`MAX_PROCESSES`] listening ones, by pid.
pub(super) fn owners(sockets: &[Socket]) -> Vec<u32> {
    let mut pids: Vec<u32> = sockets.iter().map(|socket| socket.pid).collect();
    pids.sort_unstable();
    pids.dedup();
    pids.truncate(MAX_PROCESSES);
    pids
}

/// The answer a Windows host's script would print for `sockets`, with
/// `processes` read for them: `L` per socket, then `E` or `C` and `W` for
/// each of the [`owners`] whose environment names a Herdr workspace or a
/// herdr-core terminal.
pub(super) fn answer(sockets: &[Socket], processes: &HashMap<u32, Process>) -> String {
    let mut out = String::new();
    for socket in sockets.iter().take(MAX_SOCKETS) {
        let name = processes
            .get(&socket.pid)
            .map_or("", |process| &process.name);
        let _ = writeln!(
            out,
            "L {} {} {}",
            socket.pid,
            socket.address,
            one_line(name)
        );
    }
    for pid in owners(sockets) {
        let Some(process) = processes.get(&pid) else {
            continue;
        };
        let variable = |name: &str| variable(&process.environment, name);
        if let Some(workspace) = variable("HERDR_WORKSPACE_ID") {
            let socket = variable("HERDR_SOCKET_PATH").unwrap_or_default();
            let _ = writeln!(out, "E {pid} {} {}", one_line(workspace), one_line(socket));
        } else if let Some(terminal) = variable("HC_TERMINAL_ID") {
            let socket = variable("HC_TERMINAL_SOCKET").unwrap_or_default();
            let _ = writeln!(out, "C {pid} {} {}", one_line(terminal), one_line(socket));
        } else {
            continue;
        }
        let line = one_line(&super::command_line::windows_line(&process.args));
        let line: String = line.chars().take(MAX_COMMAND).collect();
        let _ = writeln!(out, "W {pid} {line}");
    }
    out
}

/// The first non-empty value of `name` in `environment`, whose names Windows
/// compares without case.
fn variable<'a>(environment: &'a [String], name: &str) -> Option<&'a str> {
    environment
        .iter()
        .find_map(|entry| {
            let (key, value) = entry.split_once('=')?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
        .filter(|value| !value.is_empty())
}

/// `text` on one line: a control character would end the answer's line.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The image name a Windows host's answer gives a process: `node`, not
/// `node.exe`.
pub(super) fn display_name(image: &str) -> &str {
    image
        .len()
        .checked_sub(4)
        .filter(|at| image.is_char_boundary(*at) && image[*at..].eq_ignore_ascii_case(".exe"))
        .map_or(image, |at| &image[..at])
}

/// One answer for this machine, as [`answer`] writes it. Blocking: call it
/// from a worker. The process list is read afresh each time, so it never
/// holds processes that stopped listening.
#[cfg(windows)]
pub(super) fn sample() -> crate::Result<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let sockets = table::listeners()?;
    let listening: Vec<Pid> = sockets
        .iter()
        .map(|socket| Pid::from_u32(socket.pid))
        .collect();
    let owners: Vec<Pid> = owners(&sockets).into_iter().map(Pid::from_u32).collect();
    let mut system = System::new();
    // Names for every listener; command lines and environments only for the
    // processes whose workspace is looked for.
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&listening),
        true,
        ProcessRefreshKind::nothing(),
    );
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&owners),
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_environ(UpdateKind::Always),
    );
    let text = |values: &[std::ffi::OsString]| -> Vec<String> {
        values
            .iter()
            .map(|value| value.to_string_lossy().into_owned())
            .collect()
    };
    let processes = system
        .processes()
        .iter()
        .map(|(pid, process)| {
            let owner = owners.contains(pid);
            let read =
                |values: &[std::ffi::OsString]| if owner { text(values) } else { Vec::new() };
            (
                pid.as_u32(),
                Process {
                    name: display_name(&process.name().to_string_lossy()).to_owned(),
                    args: read(process.cmd()),
                    environment: read(process.environ()),
                },
            )
        })
        .collect();
    Ok(answer(&sockets, &processes))
}

/// The TCP listener tables, read through the IP Helper API.
#[cfg(windows)]
mod table {
    #![allow(unsafe_code)]

    use super::{MAX_SOCKETS, Socket};
    use std::{
        io,
        mem::offset_of,
        net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
            MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    /// Reads of a table that keeps growing between sizing and filling it.
    const ATTEMPTS: usize = 4;

    /// Every listening TCP socket, IPv4 first, with its process.
    pub(super) fn listeners() -> io::Result<Vec<Socket>> {
        let v4 = rows::<MIB_TCPROW_OWNER_PID>(AF_INET, offset_of!(MIB_TCPTABLE_OWNER_PID, table))?;
        let v6 =
            rows::<MIB_TCP6ROW_OWNER_PID>(AF_INET6, offset_of!(MIB_TCP6TABLE_OWNER_PID, table))?;
        let v4 = v4.into_iter().map(|row| Socket {
            pid: row.dwOwningPid,
            // The address is in network order, as its bytes lie in memory.
            address: SocketAddr::new(
                Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes()).into(),
                port(row.dwLocalPort),
            ),
        });
        let v6 = v6.into_iter().map(|row| Socket {
            pid: row.dwOwningPid,
            address: SocketAddr::new(
                Ipv6Addr::from(row.ucLocalAddr).into(),
                port(row.dwLocalPort),
            ),
        });
        Ok(v4.chain(v6).take(MAX_SOCKETS).collect())
    }

    /// A port, kept in network order in the low word.
    fn port(raw: u32) -> u16 {
        let [high, low, ..] = raw.to_ne_bytes();
        u16::from_be_bytes([high, low])
    }

    /// One family's listener rows: the table is a row count, then the rows
    /// from `offset`.
    fn rows<Row: Copy>(family: u16, offset: usize) -> io::Result<Vec<Row>> {
        let mut size = 0u32;
        for _ in 0..ATTEMPTS {
            // Whole words keep the rows aligned.
            let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
            let table = if buffer.is_empty() {
                std::ptr::null_mut()
            } else {
                buffer.as_mut_ptr().cast()
            };
            // SAFETY: `table` is null with `size` 0, or `buffer`, which holds
            // at least `size` bytes; Windows writes no more than `size` and
            // keeps no pointer past the call.
            let status = unsafe {
                GetExtendedTcpTable(
                    table,
                    &mut size,
                    0,
                    u32::from(family),
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            match status {
                NO_ERROR if buffer.is_empty() => return Ok(Vec::new()),
                NO_ERROR => return Ok(read(&buffer, offset)),
                ERROR_INSUFFICIENT_BUFFER => {}
                code => return Err(io::Error::from_raw_os_error(code as i32)),
            }
        }
        Err(io::Error::from_raw_os_error(
            ERROR_INSUFFICIENT_BUFFER as i32,
        ))
    }

    /// The rows in a filled table, no more than its buffer holds.
    fn read<Row: Copy>(buffer: &[u64], offset: usize) -> Vec<Row> {
        let bytes = size_of_val(buffer);
        let base = buffer.as_ptr().cast::<u8>();
        // SAFETY: a non-empty buffer holds at least the count's four bytes,
        // aligned for it.
        let count = unsafe { base.cast::<u32>().read() } as usize;
        let room = bytes.saturating_sub(offset) / size_of::<Row>();
        (0..count.min(room).min(MAX_SOCKETS))
            // SAFETY: each row lies within `buffer`, as `room` bounds it;
            // rows are plain integers, valid for any bytes.
            .map(|index| unsafe {
                base.add(offset + index * size_of::<Row>())
                    .cast::<Row>()
                    .read_unaligned()
            })
            .collect()
    }
}
