//! Resolve once. The host's resolver may block indefinitely, so isolate it
//! in a cancellable, time- and output-limited child. Never use a shell.

use super::{Policy, input, wait};
use std::{
    io::{self, ErrorKind, Read},
    net::{Ipv4Addr, SocketAddrV4},
    os::{fd::AsRawFd, unix::net::UnixStream},
    process::Stdio,
    time::{Duration, Instant},
};

pub(super) fn destination(
    host: &str,
    port: u16,
    policy: &Policy,
    cancel: &UnixStream,
) -> io::Result<SocketAddrV4> {
    let addresses = match host.parse() {
        Ok(ip) => vec![ip],
        Err(_) => lookup(host, cancel)?,
    };
    select(&addresses, port, policy, &interfaces()?)
}

pub(super) fn select(
    addresses: &[Ipv4Addr],
    port: u16,
    policy: &Policy,
    interfaces: &[(Ipv4Addr, Ipv4Addr)],
) -> io::Result<SocketAddrV4> {
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|ip| !policy.permits_ip(SocketAddrV4::new(*ip, port), interfaces))
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(SocketAddrV4::new(addresses[0], port))
}

fn lookup(host: &str, cancel: &UnixStream) -> io::Result<Vec<Ipv4Addr>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let getent = option_env!("SHEPRD_SANDBOX_HOST_GETENT").unwrap_or("/usr/bin/getent");
    let mut child = sheprd_client::new_command(getent)
        .env_clear()
        .args(["-s", "dns", "ahostsv4", &format!("{host}.")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| {
        let mut pipe = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        let mut response = Vec::new();
        let mut buf = [0; 4096];
        while response.len() <= 32 * 1024 {
            wait(cancel, &mut [input(-1), input(pipe.as_raw_fd())], deadline)?;
            let n = pipe.read(&mut buf)?;
            if n == 0 {
                return parse(&response);
            }
            response.extend_from_slice(&buf[..n]);
        }
        Err(ErrorKind::InvalidData.into())
    })();
    if result.is_ok() {
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait()? {
                return if status.success() {
                    result
                } else {
                    Err(ErrorKind::NotFound.into())
                };
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    result.and(Err(ErrorKind::TimedOut.into()))
}

pub(super) fn parse(bytes: &[u8]) -> io::Result<Vec<Ipv4Addr>> {
    let mut addresses = Vec::new();
    for line in std::str::from_utf8(bytes)
        .map_err(io::Error::other)?
        .lines()
    {
        let ip = line
            .split_ascii_whitespace()
            .next()
            .ok_or(ErrorKind::InvalidData)?
            .parse::<Ipv4Addr>()
            .map_err(io::Error::other)?;
        if !addresses.contains(&ip) {
            if addresses.len() >= 64 {
                return Err(ErrorKind::InvalidData.into());
            }
            addresses.push(ip);
        }
    }
    Ok(addresses)
}

#[allow(unsafe_code)]
fn interfaces() -> io::Result<Vec<(Ipv4Addr, Ipv4Addr)>> {
    let mut list = std::ptr::null_mut();
    // SAFETY: std has no interface enumeration. getifaddrs initializes
    // the list on success. All pointers are borrowed only until freeifaddrs,
    // and we read sockaddr_in only for non-null IPv4 addresses and masks.
    unsafe {
        if libc::getifaddrs(&raw mut list) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut result = Vec::new();
        let mut item = list;
        while !item.is_null() {
            let entry = &*item;
            item = entry.ifa_next;
            let addr = entry.ifa_addr;
            if addr.is_null() || i32::from((*addr).sa_family) != libc::AF_INET {
                continue;
            }
            let mask = entry.ifa_netmask;
            if mask.is_null()
                || i32::from((*mask).sa_family) != libc::AF_INET
                || result.len() >= 4096
            {
                libc::freeifaddrs(list);
                return Err(ErrorKind::InvalidData.into());
            }
            let ip = |p: *const libc::sockaddr| {
                Ipv4Addr::from(
                    (*p.cast::<libc::sockaddr_in>())
                        .sin_addr
                        .s_addr
                        .to_ne_bytes(),
                )
            };
            result.push((ip(addr), ip(mask)));
        }
        libc::freeifaddrs(list);
        Ok(result)
    }
}
