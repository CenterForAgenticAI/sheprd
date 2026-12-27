//! The smallest HTTP server that a scrape needs: one thread, one request at a
//! time, on 127.0.0.1 only. Anything on this computer can reach it, web pages
//! in a browser included, so requests are bounded in size and time, and one
//! whose `Host` is not this computer is refused: a site that points its own
//! name at 127.0.0.1 cannot read the numbers.

use super::{
    tally::Tally,
    text::{Text, render},
};
use crate::system_load::Stop;
use std::{
    io::{self, Read as _, Write as _},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    num::NonZeroU16,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// A scraper's headers are a few hundred bytes.
const MAX_REQUEST: usize = 8 * 1024;
/// How long one request may take, to read and to answer.
const TIMEOUT: Duration = Duration::from_secs(2);
/// How long to wait before asking again for a port that is taken.
const RETRY: Duration = Duration::from_secs(2);

struct Shared {
    stop: Stop,
    tally: Mutex<Arc<Tally>>,
}

/// A running exporter; dropping it closes the port.
pub(super) struct Server {
    port: NonZeroU16,
    shared: Arc<Shared>,
}

impl Server {
    pub fn start(port: NonZeroU16) -> Option<Self> {
        let shared = Arc::new(Shared {
            stop: Stop::default(),
            tally: Mutex::default(),
        });
        let theirs = shared.clone();
        thread::Builder::new()
            .name("sheprd-prometheus".into())
            .spawn(move || run(port, &theirs))
            .inspect_err(|error| {
                tracing::warn!(category = "prometheus", %error, "could not start the metrics thread");
            })
            .ok()?;
        Some(Self { port, shared })
    }

    pub fn port(&self) -> NonZeroU16 {
        self.port
    }

    pub fn publish(&self, tally: Arc<Tally>) {
        *self
            .shared
            .tally
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = tally;
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.stop();
        // Wakes the thread from `accept`. On loopback this answers at once,
        // whether or not anything listens.
        let _ = TcpStream::connect_timeout(&address(self.port), Duration::from_millis(50));
    }
}

fn address(port: NonZeroU16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port.get()).into()
}

fn run(port: NonZeroU16, shared: &Shared) {
    let Some(listener) = bind(port, shared) else {
        return;
    };
    tracing::info!(category = "prometheus", %port, "serving metrics on 127.0.0.1");
    let mut own = Own::default();
    for stream in listener.incoming() {
        if shared.stop.stopped() {
            return;
        }
        let answered = stream.and_then(|stream| {
            answer(stream, || {
                let tally = shared
                    .tally
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                render(&tally) + &own.render()
            })
        });
        if let Err(error) = answered {
            tracing::debug!(category = "prometheus", %error, "a scrape failed");
            // Out of file descriptors, `accept` fails at once, over and over.
            if !shared.stop.wait(Instant::now() + Duration::from_millis(50)) {
                return;
            }
        }
    }
}

/// The listener, once the port is free, or `None` when stopped first.
fn bind(port: NonZeroU16, shared: &Shared) -> Option<TcpListener> {
    let mut warned = false;
    loop {
        match TcpListener::bind(address(port)) {
            Ok(listener) => return (!shared.stop.stopped()).then_some(listener),
            Err(error) if !warned => {
                warned = true;
                tracing::warn!(
                    category = "prometheus", %port, %error,
                    "could not open the metrics port; trying again. Set another with `port` under [prometheus]"
                );
            }
            Err(_) => {}
        }
        if !shared.stop.wait(Instant::now() + RETRY) {
            return None;
        }
    }
}

/// What a request gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reply {
    Metrics,
    Refused(&'static str),
}

/// Reads `head`, a request up to its blank line.
pub(super) fn reply(head: &str) -> Reply {
    let mut lines = head.split("\r\n");
    let mut request = lines.next().unwrap_or_default().split(' ');
    let (method, target, version) = (request.next(), request.next(), request.next());
    let (Some(method), Some(target), Some("HTTP/1.0" | "HTTP/1.1"), None) =
        (method, target, version, request.next())
    else {
        return Reply::Refused("400 Bad Request");
    };
    let mut hosts = lines
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim());
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return Reply::Refused("400 Bad Request");
    };
    if !this_computer(host) {
        return Reply::Refused("403 Forbidden");
    }
    if target.split('?').next() != Some("/metrics") {
        return Reply::Refused("404 Not Found");
    }
    if method != "GET" {
        return Reply::Refused("405 Method Not Allowed");
    }
    Reply::Metrics
}

/// Whether a `Host` header names this computer, on any port: an SSH tunnel's
/// is its own.
fn this_computer(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => host,
    };
    name == "127.0.0.1" || name == "[::1]" || name.eq_ignore_ascii_case("localhost")
}

fn answer(mut stream: TcpStream, metrics: impl FnOnce() -> String) -> io::Result<()> {
    let due = Instant::now() + TIMEOUT;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    let end = loop {
        let left = due.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            // Closed without a request, as a port scan or `drop` does.
            return Ok(());
        }
        head.extend_from_slice(&chunk[..read]);
        if let Some(end) = head.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            break end;
        }
        if head.len() > MAX_REQUEST {
            return refuse(&mut stream, "431 Request Header Fields Too Large");
        }
    };
    match reply(&String::from_utf8_lossy(&head[..end])) {
        Reply::Metrics => {
            let body = metrics();
            respond(
                &mut stream,
                "200 OK",
                "text/plain; version=0.0.4; charset=utf-8",
                &body,
            )
        }
        Reply::Refused(status) => refuse(&mut stream, status),
    }
}

fn refuse(stream: &mut TcpStream, status: &str) -> io::Result<()> {
    respond(stream, status, "text/plain; charset=utf-8", "")
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &str) -> io::Result<()> {
    let length = body.len();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}"
    );
    stream.write_all(response.as_bytes())
}

/// This process, read when scraped.
#[derive(Default)]
struct Own {
    scrapes: u64,
    system: sysinfo::System,
}

impl Own {
    fn render(&mut self) -> String {
        self.scrapes += 1;
        let mut text = Text::default();
        text.counter(
            "sheprd_scrapes_total",
            "Scrapes answered since the exporter started.",
            self.scrapes,
        );
        let Ok(pid) = sysinfo::get_current_pid() else {
            return text.into_string();
        };
        self.system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory(),
        );
        if let Some(process) = self.system.process(pid) {
            let cpu = Duration::from_millis(process.accumulated_cpu_time()).as_secs_f64();
            text.counter(
                "process_cpu_seconds_total",
                "CPU time used, user and system, in seconds.",
                cpu,
            );
            text.gauge(
                "process_resident_memory_bytes",
                "Memory it holds in RAM, in bytes.",
                process.memory(),
            );
            text.gauge(
                "process_start_time_seconds",
                "When it started, in Unix seconds.",
                process.start_time(),
            );
        }
        text.into_string()
    }
}
