//! A host-only control channel. Linux abstract Unix sockets disappear with
//! the last handle. Authenticate both ends, including the PID of the broker
//! the CLI actually selected, before transmitting any policy.

use super::Policy;
use crate::{Error, HostBackend, Result};
use sheprd_machine_broker_client::{
    Client,
    protocol::{LeaseId, MachineState},
};
use sheprd_machine_host::Name;
use std::{
    fmt,
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::{
        fd::AsRawFd,
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixListener, UnixStream},
    },
    path::Path,
    time::{Duration, Instant},
};

const MAX_MESSAGE: usize = 20 * 1024;

impl HostBackend {
    /// Local Linux CLI only. A query or revocation does not boot a stopped VM.
    pub fn sandbox_network(
        client: &mut Client,
        lease: &LeaseId,
        name: &Name,
        broker: &Path,
        args: &[String],
    ) -> Result<impl serde::Serialize + fmt::Display + use<>> {
        let update = parse(args)?;
        let machine = client
            .list_machines()?
            .into_iter()
            .find(|m| m.name == name.as_str() && m.sandbox)
            .ok_or_else(|| Error::NotFound(format!("sandbox {name}")))?;
        if machine.state == MachineState::Stopped {
            if matches!(update, None | Some(Policy::Offline)) {
                return Ok(Policy::Offline);
            }
            eprintln!("Starting sandbox {name}");
            client.start(lease)?;
        }
        let pid = peer(&UnixStream::connect(broker)?)?;
        Ok(request(name, pid, args)?)
    }
}

fn parse(args: &[String]) -> Result<Option<Policy>> {
    if args.is_empty() {
        return Ok(None);
    }
    Policy::parse(args).map(Some).ok_or_else(|| Error::InvalidRequest(
        "expected offline, public, restricted DOMAIN..., or private IPv4:PORT... (1–64 exact entries)".into()
    ))
}

fn address(name: &Name, pid: u32) -> io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(format!("sheprd.network.{pid}.{name}"))
}

pub(super) fn listen(name: &Name) -> io::Result<UnixListener> {
    UnixListener::bind_addr(&address(name, std::process::id())?)
}

#[allow(unsafe_code)]
pub(super) fn uid() -> u32 {
    // SAFETY: geteuid takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

#[allow(unsafe_code)]
pub(super) fn peer(stream: &UnixStream) -> io::Result<u32> {
    let mut cred = libc::ucred {
        uid: 0,
        gid: 0,
        pid: 0,
    };
    let size = size_of::<libc::ucred>() as libc::socklen_t;
    let mut len = size;
    // SAFETY: std's peer_cred is unstable. The live socket is borrowed,
    // cred is an initialized ucred and len is exactly its writable size.
    if unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &raw mut len,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if len != size || cred.uid != uid() || cred.pid <= 0 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(cred.pid as u32)
}

pub(super) fn request(name: &Name, pid: u32, args: &[String]) -> io::Result<Policy> {
    let mut stream = UnixStream::connect_addr(&address(name, pid)?)?;
    if peer(&stream)? != pid {
        return Err(ErrorKind::PermissionDenied.into());
    }
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    stream.write_all(&serde_json::to_vec(args)?)?;
    stream.shutdown(Shutdown::Write)?;
    let reply = read(&stream, Duration::from_secs(5))?;
    if reply.is_empty() {
        return Err(io::Error::other(
            "sandbox network change failed; check network status",
        ));
    }
    Ok(serde_json::from_slice(&reply)?)
}

pub(super) fn handle(
    mut stream: UnixStream,
    work: impl FnOnce(Option<Policy>) -> io::Result<Policy>,
) -> io::Result<()> {
    peer(&stream)?;
    let input = read(&stream, Duration::from_millis(200))?;
    let args: Vec<String> = serde_json::from_slice(&input)?;
    let update = parse(&args).map_err(io::Error::other)?;
    let policy = work(update)?;
    stream.set_write_timeout(Some(Duration::from_millis(200)))?;
    stream.write_all(&serde_json::to_vec(&policy)?)
}

fn read(mut stream: &UnixStream, limit: Duration) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + limit;
    let mut buf = [0; 4096];
    let mut message = Vec::new();
    while message.len() <= MAX_MESSAGE {
        stream.set_read_timeout(Some(
            deadline
                .checked_duration_since(Instant::now())
                .ok_or(ErrorKind::TimedOut)?,
        ))?;
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Ok(message);
        }
        message.extend_from_slice(&buf[..n]);
    }
    Err(ErrorKind::InvalidData.into())
}
