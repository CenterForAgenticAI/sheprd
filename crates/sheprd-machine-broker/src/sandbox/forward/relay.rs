use super::{ExitCode, USAGE};
use crate::sandbox::{Options, connect, person, require_sandbox};
use sheprd_machine_broker_client::{
    Client,
    protocol::{ClaimTarget, LeaseInfo, LeasePolicy, LeaseRole},
};
use sheprd_machine_host::{Name, backend::kvm::process::display_socket, store};
use std::{
    fs,
    io::{self, ErrorKind, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    os::unix::{
        fs::{FileTypeExt as _, MetadataExt as _},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_STREAMS: usize = 16;
const CHUNK: usize = 32 * 1024;
const IDLE: Duration = Duration::from_secs(120);
const CHECK: Duration = Duration::from_millis(100);
const TIMEOUT: Duration = Duration::from_millis(500);
const CONNECT: Duration = Duration::from_secs(2);
const RENEW: Duration = Duration::from_secs(5);
const HELPER: &str = "/run/sheprd/agent/forward.py";

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Broker(#[from] sheprd_machine_broker_client::Error),
    #[error("sandbox forwarding failed: {0}")]
    Io(#[from] io::Error),
    #[error("could not start the sandbox forwarder; restart the sandbox with an up-to-date broker")]
    Helper,
    #[error("the sandbox is no longer under this command's control")]
    Lost,
}

struct Preview {
    name: Name,
    guest: u16,
    local: u16,
    opts: Options,
}

fn port(value: &str) -> Option<u16> {
    value
        .parse()
        .ok()
        .filter(|_| value.bytes().all(|b| b.is_ascii_digit()))
}

fn parse(args: &[String]) -> Option<Preview> {
    let mut opts = Options::default();
    let mut local = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" if !opts.json => opts.json = true,
            "--socket" if opts.socket.is_none() => {
                let path = args.next()?;
                if path.is_empty() || path.starts_with('-') {
                    return None;
                }
                opts.socket = Some(path.into());
            }
            "--local-port" if local.is_none() => local = Some(port(args.next()?)?),
            other if other.starts_with('-') => return None,
            _ => opts.positional.push(arg.clone()),
        }
    }
    let [name, guest] = opts.positional.as_slice() else {
        return None;
    };
    Some(Preview {
        name: Name::try_from(name.clone()).ok()?,
        guest: port(guest).filter(|&n| n != 0)?,
        local: local.unwrap_or(0),
        opts,
    })
}

pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    let preview = parse(args).ok_or_else(|| format!("usage: {USAGE}"))?;
    let name = preview.name.as_str();
    let mut client = connect(&preview.opts)?;
    require_sandbox(&mut client, name)?;
    let folder = store::folder(&preview.name).map_err(|err| err.to_string())?;
    // Firecracker and QEMU share the host's private runtime directory.
    // Never call prepare_runtime here: it removes old sockets.
    let socket = display_socket(&preview.name, &folder).with_file_name("agent.sock");
    let stopping = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&stopping);
    let shutdown = crate::signals::Shutdown::catch();
    thread::Builder::new()
        .spawn(move || {
            shutdown.serve_until(move || stop.store(true, Ordering::Release));
        })
        .map_err(|err| err.to_string())?;

    eprintln!("Starting a local preview of {name} port {}…", preview.guest);
    let target = ClaimTarget::Machine {
        name: name.to_owned(),
    };
    let policy = LeasePolicy {
        ttl_seconds: 15,
        ..LeasePolicy::default()
    };
    let mut guard = client
        .claim_guard(target, person()?, policy)
        .map_err(|err| err.to_string())?;
    // The name could have been replaced between the listing and the claim.
    require_sandbox(guard.client(), name)?;
    let lease = guard.info().ok_or("missing sandbox lease")?.clone();
    let result = preview.serve(guard.client(), &lease, socket, &stopping);
    let released = guard.release();
    result.map_err(|err| err.to_string())?;
    released.map_err(|err| err.to_string())?;
    Ok(ExitCode::SUCCESS)
}

impl Preview {
    fn serve(
        &self,
        client: &mut Client,
        lease: &LeaseInfo,
        socket: PathBuf,
        stopping: &AtomicBool,
    ) -> Result<(), Error> {
        if lease.machine != self.name.as_str() || !active(lease, lease) {
            return Err(Error::Lost);
        }
        let machine = client.start(&lease.lease_id)?;
        if !machine.sandbox || machine.name != lease.machine {
            return Err(Error::Lost);
        }
        if stopping.load(Ordering::Acquire) {
            return Ok(());
        }
        private_socket(&socket)?;
        let guest = Guest::launch(client, lease, self.guest, socket)?;
        client.set_timeouts(TIMEOUT, TIMEOUT)?;
        let mut control = guest.control()?;
        control.set_read_timeout(Some(TIMEOUT))?;
        control.set_write_timeout(Some(TIMEOUT))?;
        ping(&mut control)?;
        let mut renewed = Instant::now();
        let mut check = || {
            let current = if renewed.elapsed() >= RENEW {
                renewed = Instant::now();
                client.renew(&lease.lease_id, None)?
            } else {
                client.check_lease(&lease.lease_id)?
            };
            if !active(lease, &current) {
                return Err(Error::Lost);
            }
            Ok(())
        };
        check()?;
        if stopping.load(Ordering::Acquire) {
            return Ok(());
        }
        let listener = listen(self.local)?;
        self.announce(&mut io::stdout().lock(), listener.local_addr()?.port())?;
        serve(listener, guest, control, stopping, check)
    }

    fn announce(&self, out: &mut impl Write, local: u16) -> io::Result<()> {
        let url = format!("http://127.0.0.1:{local}/");
        if self.opts.json {
            writeln!(
                out,
                "{}",
                serde_json::json!({
                    "machine": self.name.as_str(), "guest_port": self.guest,
                    "local_port": local, "url": url
                })
            )?;
        } else {
            writeln!(
                out,
                "{url} → {} 127.0.0.1:{} (Ctrl-C to stop)",
                self.name, self.guest
            )?;
        }
        out.flush()
    }
}

fn active(expected: &LeaseInfo, current: &LeaseInfo) -> bool {
    current.lease_id == expected.lease_id
        && current.machine == expected.machine
        && current.owner == expected.owner
        && current.role == LeaseRole::Driver
        && current.paused_for_human.is_none()
        && current.expires_in_seconds > 0
}

fn private_socket(path: &Path) -> io::Result<()> {
    let uid = fs::metadata("/proc/self")?.uid();
    let dir = fs::symlink_metadata(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let socket = fs::symlink_metadata(path)?;
    if !dir.is_dir()
        || dir.uid() != uid
        || dir.mode() & 0o077 != 0
        || !socket.file_type().is_socket()
        || socket.uid() != uid
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

#[derive(Clone)]
struct Guest {
    socket: PathBuf,
    port: u32,
    cookie: [u8; 32],
}

impl Guest {
    // Even a wedged Firecracker with a full accept queue must not strand
    // the lease. UnixStream::connect itself has no timeout.
    fn control(&self) -> io::Result<UnixStream> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let guest = self.clone();
        thread::Builder::new().spawn(move || {
            let _ = tx.send(guest.open());
        })?;
        rx.recv_timeout(CONNECT).map_err(|_| ErrorKind::TimedOut)?
    }

    fn launch(
        client: &mut Client,
        lease: &LeaseInfo,
        guest: u16,
        socket: PathBuf,
    ) -> Result<Self, Error> {
        // Choose the vsock endpoint here. Nothing returned by the guest
        // may select a host path, destination, or another agent's port.
        let mut random = [0; 4];
        getrandom::fill(&mut random).map_err(|_| Error::Helper)?;
        let port = (u32::from_ne_bytes(random) & 0x3fff_ffff) + 65536;
        let argv = vec![
            "/usr/bin/python3".into(),
            "-I".into(),
            HELPER.into(),
            guest.to_string(),
            port.to_string(),
        ];
        let done = client.agent_exec(&lease.lease_id, argv, Some("/".into()), 5000)?;
        if done.status != Some(0) || done.truncated || done.timed_out {
            return Err(Error::Helper);
        }
        let cookie = done.stdout.strip_suffix('\n').ok_or(Error::Helper)?;
        if !cookie.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Helper);
        }
        Ok(Self {
            socket,
            port,
            cookie: cookie.as_bytes().try_into().map_err(|_| Error::Helper)?,
        })
    }

    fn open(&self) -> io::Result<UnixStream> {
        private_socket(&self.socket)?;
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_write_timeout(Some(CONNECT))?;
        stream.set_read_timeout(Some(CONNECT))?;
        // Firecracker parses the first readable chunk. Format before writing
        // so it never sees a separate prefix before the port.
        stream.write_all(format!("CONNECT {}\n", self.port).as_bytes())?;
        // Firecracker's OK line can arrive in the same read as the guest
        // cookie. Read exactly those bytes, never a browser payload.
        let mut line = [0u8; 16];
        let mut len = 0;
        loop {
            let byte = line.get_mut(len).ok_or(ErrorKind::InvalidData)?;
            stream.read_exact(std::slice::from_mut(byte))?;
            if *byte == b'\n' {
                break;
            }
            len += 1;
        }
        let valid = line[..len]
            .strip_prefix(b"OK ")
            .is_some_and(|number| !number.is_empty() && number.iter().all(u8::is_ascii_digit));
        if !valid {
            return Err(ErrorKind::ConnectionRefused.into());
        }
        let mut cookie = [0; 32];
        stream.read_exact(&mut cookie)?;
        if cookie != self.cookie {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(stream)
    }
}

fn listen(port: u16) -> io::Result<TcpListener> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn ping(control: &mut UnixStream) -> io::Result<()> {
    control.write_all(b".")?;
    let mut answer = [0];
    control.read_exact(&mut answer)?;
    if answer != *b"." {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

/// One thread owns all browser sockets and pumps both directions. A
/// blocked broker check therefore stops all traffic. Only the bounded
/// connection handshakes run in workers, without any browser descriptors.
fn serve(
    listener: TcpListener,
    guest: Guest,
    mut control: UnixStream,
    stopping: &AtomicBool,
    mut check: impl FnMut() -> Result<(), Error>,
) -> Result<(), Error> {
    let mut pending = Vec::new();
    let mut streams = Vec::new();
    let mut checked = Instant::now();
    let mut heartbeat = checked;
    while !stopping.load(Ordering::Acquire) {
        if heartbeat.elapsed() >= Duration::from_secs(1) {
            ping(&mut control)?;
            heartbeat = Instant::now();
        }
        for _ in 0..MAX_STREAMS {
            match listener.accept() {
                Ok((browser, peer))
                    if peer.ip().is_loopback() && pending.len() + streams.len() < MAX_STREAMS =>
                {
                    let guest = guest.clone();
                    let worker = thread::Builder::new().spawn(move || guest.open())?;
                    pending.push((browser, worker, Instant::now()));
                }
                Ok(_) => (),
                Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                Err(err) => return Err(err.into()),
            }
        }
        let ready = pending.iter().any(|(_, worker, _)| worker.is_finished());
        if ready || checked.elapsed() >= CHECK {
            check()?;
            checked = Instant::now();
        }
        if stopping.load(Ordering::Acquire) {
            break;
        }
        if ready {
            for i in (0..pending.len()).rev() {
                if pending[i].1.is_finished() {
                    let (browser, worker, _) = pending.swap_remove(i);
                    let socket = worker.join().map_err(|_| Error::Helper)??;
                    streams.push(Stream::new(browser, socket)?);
                }
            }
        }
        if pending
            .iter()
            .any(|(_, _, start)| start.elapsed() >= CONNECT)
        {
            return Err(io::Error::from(ErrorKind::TimedOut).into());
        }
        let mut moved = false;
        streams.retain_mut(|stream| stream.pump(&mut moved).unwrap_or(false));
        if !moved {
            thread::sleep(Duration::from_millis(if streams.is_empty() {
                15
            } else {
                4
            }));
        }
    }
    Ok(())
}

struct Stream {
    browser: TcpStream,
    guest: UnixStream,
    upload: Pipe,
    download: Pipe,
    activity: Instant,
}

impl Stream {
    fn new(browser: TcpStream, mut guest: UnixStream) -> io::Result<Self> {
        browser.set_nonblocking(true)?;
        guest.set_nonblocking(true)?;
        guest.write_all(b"+")?;
        Ok(Self {
            browser,
            guest,
            upload: Pipe::new(),
            download: Pipe::new(),
            activity: Instant::now(),
        })
    }

    fn pump(&mut self, moved: &mut bool) -> io::Result<bool> {
        let up = self
            .upload
            .pump(&mut self.browser, &mut self.guest, UnixStream::shutdown)?;
        let down = self
            .download
            .pump(&mut self.guest, &mut self.browser, TcpStream::shutdown)?;
        if up || down {
            self.activity = Instant::now();
            *moved = true;
        }
        Ok(!(self.upload.closed && self.download.closed) && self.activity.elapsed() < IDLE)
    }
}

struct Pipe {
    bytes: Box<[u8]>,
    pending: std::ops::Range<usize>,
    closed: bool,
}

impl Pipe {
    fn new() -> Self {
        Self {
            bytes: vec![0; CHUNK].into_boxed_slice(),
            pending: 0..0,
            closed: false,
        }
    }

    fn pump<W: Write>(
        &mut self,
        from: &mut impl Read,
        to: &mut W,
        shutdown: impl FnOnce(&W, Shutdown) -> io::Result<()>,
    ) -> io::Result<bool> {
        if self.closed {
            return Ok(false);
        }
        if self.pending.is_empty() {
            match from.read(&mut self.bytes) {
                Ok(0) => {
                    shutdown(to, Shutdown::Write)?;
                    self.closed = true;
                    return Ok(false);
                }
                Ok(n) => self.pending = 0..n,
                Err(err) if err.kind() == ErrorKind::WouldBlock => return Ok(false),
                Err(err) => return Err(err),
            }
        }
        match to.write(&self.bytes[self.pending.clone()]) {
            Ok(0) => Err(ErrorKind::WriteZero.into()),
            Ok(n) => {
                self.pending.start += n;
                Ok(true)
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => Ok(false),
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
#[allow(clippy::unwrap_used)]
mod tests;
