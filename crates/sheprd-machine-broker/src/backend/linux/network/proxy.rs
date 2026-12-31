//! One request per guest connection. HTTP is reconstructed in origin form.
//! CONNECT is a tunnel only to a checked, pinned IPv4 socket.

use super::{Policy, input, resolve, tls, wait};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{Shutdown, TcpStream},
    os::{fd::AsRawFd, unix::net::UnixStream},
    time::{Duration, Instant},
};

const HEADER: usize = 16 * 1024;
const IDLE: Duration = Duration::from_secs(30);
const SESSION: Duration = Duration::from_secs(600);
const MAX_BYTES: usize = 1024 * 1024 * 1024;
const DENIED: &[u8] = b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";

pub(super) struct Request {
    pub(super) host: String,
    pub(super) port: u16,
    pub(super) http: Option<Vec<u8>>,
}

pub(super) fn parse(data: &[u8], policy: &Policy) -> Option<Request> {
    if data.len() > HEADER
        || !data.ends_with(b"\r\n\r\n")
        || data.windows(2).any(|w| (w[0] == b'\r') != (w[1] == b'\n'))
        || data
            .iter()
            .any(|b| !matches!(b, b' '..=b'~' | b'\r' | b'\n'))
    {
        return None;
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    if req.parse(data).ok()? != httparse::Status::Complete(data.len()) {
        return None;
    }
    let method = req.method?;
    let target = req.path?;
    if !data.starts_with(method.as_bytes())
        || target.contains(['#', '\\', '@']) && method == "CONNECT"
    {
        return None;
    }
    let (authority, path) = match method {
        "CONNECT" => (target, None),
        "GET" | "HEAD" => {
            let rest = target.strip_prefix("http://")?;
            if rest.contains(['#', '\\']) {
                return None;
            }
            let (host, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
            if path.starts_with("//") {
                return None;
            }
            (host, Some(path))
        }
        _ => return None,
    };
    let (host, port) = match authority.split_once(':') {
        Some((host, value)) => {
            let port = value.parse::<u16>().ok()?;
            if port == 0 || value != port.to_string() {
                return None;
            }
            (host, port)
        }
        None if path.is_some() => (authority, 80),
        None => return None,
    };
    let host = host.to_ascii_lowercase();
    if !policy.permits(&host, port, path.is_none()) {
        return None;
    }

    let mut http = path.map(|path| {
        let root = if path.starts_with('/') { "" } else { "/" };
        format!("{method} {root}{path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n")
            .into_bytes()
    });
    let mut seen_host = false;
    for header in req.headers {
        match header.name.to_ascii_lowercase().as_str() {
            "host" => {
                let value = std::str::from_utf8(header.value).ok()?;
                if seen_host
                    || !(value.eq_ignore_ascii_case(authority)
                        || (port == 80
                            && path.is_some()
                            && (value.eq_ignore_ascii_case(&host)
                                || value.eq_ignore_ascii_case(&format!("{host}:80")))))
                {
                    return None;
                }
                seen_host = true;
            }
            "content-length" | "transfer-encoding" | "upgrade" | "trailer" | "expect" => {
                return None;
            }
            "connection" | "proxy-connection" | "proxy-authorization" | "keep-alive" | "te" => {}
            _ => {
                if let Some(bytes) = &mut http {
                    bytes.extend_from_slice(header.name.as_bytes());
                    bytes.extend_from_slice(b": ");
                    bytes.extend_from_slice(header.value);
                    bytes.extend_from_slice(b"\r\n");
                }
            }
        }
    }
    if !seen_host && req.version? != 0 {
        return None;
    }
    if let Some(bytes) = &mut http {
        bytes.extend_from_slice(b"\r\n");
    }
    Some(Request { host, port, http })
}

pub(super) fn serve(mut guest: UnixStream, policy: &Policy, cancel: &UnixStream) {
    let deadline = Instant::now() + SESSION;
    let (request, mut upstream) = match connect(&mut guest, policy, cancel) {
        Ok(pair) => pair,
        Err(error) => {
            if error.kind() != ErrorKind::Interrupted {
                let _ = guest.set_nonblocking(true);
                let _ = guest.write(DENIED);
            }
            return;
        }
    };
    let _ = exchange(&mut guest, &mut upstream, request, policy, cancel, deadline);
}

fn connect(
    guest: &mut UnixStream,
    policy: &Policy,
    cancel: &UnixStream,
) -> io::Result<(Request, TcpStream)> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut buf = [0; HEADER];
    let mut n = 0;
    guest.set_nonblocking(true)?;
    loop {
        wait(cancel, &mut [input(-1), input(guest.as_raw_fd())], deadline)?;
        let read = guest.read(&mut buf[n..])?;
        if read == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let start = n.saturating_sub(3);
        n += read;
        if buf[start..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if n == HEADER {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    let request = parse(&buf[..n], policy).ok_or(ErrorKind::PermissionDenied)?;
    let addr = resolve::destination(&request.host, request.port, policy, cancel)?;
    let upstream = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(2))?;
    upstream.set_nonblocking(true)?;
    Ok((request, upstream))
}

fn exchange(
    guest: &mut UnixStream,
    upstream: &mut TcpStream,
    request: Request,
    policy: &Policy,
    cancel: &UnixStream,
    deadline: Instant,
) -> io::Result<()> {
    let tunnel = request.http.is_none();
    let handshake = Instant::now() + Duration::from_secs(10);
    if let Some(bytes) = request.http {
        send(upstream, &bytes, cancel, handshake)?;
    } else {
        send(
            guest,
            b"HTTP/1.1 200 Connection Established\r\n\r\n",
            cancel,
            handshake,
        )?;
        if matches!(policy, Policy::Restricted { .. }) {
            let hello = tls::hello(&request.host, |mut buf| {
                while !buf.is_empty() {
                    wait(
                        cancel,
                        &mut [input(-1), input(guest.as_raw_fd())],
                        handshake,
                    )?;
                    let n = guest.read(buf)?;
                    if n == 0 {
                        return Err(ErrorKind::UnexpectedEof.into());
                    }
                    buf = &mut buf[n..];
                }
                Ok(())
            })?;
            send(upstream, &hello, cancel, handshake)?;
        }
    }
    relay(guest, upstream, tunnel, cancel, deadline)
}

fn send(
    out: &mut (impl Write + AsRawFd),
    mut bytes: &[u8],
    cancel: &UnixStream,
    deadline: Instant,
) -> io::Result<()> {
    while !bytes.is_empty() {
        let mut fd = input(out.as_raw_fd());
        fd.events = libc::POLLOUT;
        wait(cancel, &mut [input(-1), fd], deadline)?;
        let n = out.write(bytes)?;
        if n == 0 {
            return Err(ErrorKind::WriteZero.into());
        }
        bytes = &bytes[n..];
    }
    Ok(())
}

pub(super) fn relay(
    guest: &mut UnixStream,
    upstream: &mut TcpStream,
    tunnel: bool,
    cancel: &UnixStream,
    deadline: Instant,
) -> io::Result<()> {
    let mut chunk = [0; 32 * 1024];
    let mut budget = MAX_BYTES;
    let mut fds = [
        input(-1),
        input(guest.as_raw_fd()),
        input(upstream.as_raw_fd()),
    ];
    // Stop polling a finished reader, but let its peer send a final reply.
    while budget > 0 && (fds[1].fd >= 0 || fds[2].fd >= 0) {
        let timeout = deadline.min(Instant::now() + IDLE);
        wait(cancel, &mut fds, timeout)?;
        if fds[1].revents != 0 {
            let n = guest.read(&mut chunk[..budget.min(32 * 1024)])?;
            if n == 0 {
                fds[1].fd = -1;
                upstream.shutdown(Shutdown::Write)?;
            } else if !tunnel {
                // Plain HTTP is download-only. Never forward a body or another request.
                return Ok(());
            } else {
                send(upstream, &chunk[..n], cancel, timeout)?;
                budget -= n;
            }
        }
        if budget > 0 && fds[2].revents != 0 {
            let n = upstream.read(&mut chunk[..budget.min(32 * 1024)])?;
            if n == 0 {
                if !tunnel {
                    return Ok(());
                }
                fds[2].fd = -1;
                guest.shutdown(Shutdown::Write)?;
            } else {
                send(guest, &chunk[..n], cancel, timeout)?;
                budget -= n;
            }
        }
    }
    Ok(())
}
