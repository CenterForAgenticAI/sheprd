use super::{
    super::{
        ClaimTarget, Client, ExitCode, LeasePolicy, NO_STATUS, Options, person, resolve_socket,
        split_command,
    },
    HELP,
};
use sheprd_machine_broker_client::{
    Error as ClientError,
    protocol::{GuestOs, LeaseId, LeaseInfo, LeaseRole, MachineInfo, MachineState, Owner},
};
use sheprd_machine_host::{
    Name,
    backend::kvm::process::display_socket,
    metadata::{self, BootMetadata},
    store,
};
use std::{
    fs::{self, File},
    io::{self, Read as _, Write as _},
    os::{
        fd::{AsFd as _, AsRawFd as _},
        unix::{
            fs::{FileTypeExt as _, MetadataExt as _},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const MAX_TOKEN: usize = 4096;
const HANDSHAKE: Duration = Duration::from_secs(5);
const RECEIVER: &str = include_str!("receiver.py");

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("{HELP}")]
    Usage,
    #[error(
        "pipe one scoped token (1–4096 printable non-space ASCII bytes, optional final LF) to stdin"
    )]
    Input,
    #[error(
        "credential delivery requires a local Linux Firecracker sandbox with a private runtime directory"
    )]
    Unsupported,
    #[error("the sandbox driver lease is no longer active")]
    Lease,
    #[error("credential delivery timed out")]
    Expired,
    #[error("could not confirm one-shot credential delivery to the sandbox")]
    Receiver,
    #[error("could not prepare the private credential channel")]
    Io(#[from] io::Error),
    #[error("could not verify local sandbox metadata")]
    Host(#[from] sheprd_machine_host::Error),
    // Neither the broker nor a guest gets to supply diagnostic text here.
    #[error("broker request failed during credential use")]
    Broker(#[from] ClientError),
}

struct Invocation<'a> {
    name: Name,
    options: Options,
    ttl: Duration,
    command: &'a [String],
}

fn parse(args: &[String]) -> Result<Invocation<'_>, Error> {
    let (own, command) = split_command(args);
    let [name, more @ ..] = own else {
        return Err(Error::Usage);
    };
    if !command.first().is_some_and(|exe| exe.starts_with('/')) {
        return Err(Error::Usage);
    }
    let name = Name::try_from(name.clone()).map_err(|_| Error::Usage)?;
    let mut options = Options::default();
    let mut scoped = false;
    let mut ttl = None;
    let mut flags = more.iter().map(String::as_str);
    while let Some(flag) = flags.next() {
        match flag {
            "--scoped-stdin" if !scoped => scoped = true,
            "--ttl" if ttl.is_none() => {
                let value = flags.next().ok_or(Error::Usage)?;
                if !value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Error::Usage);
                }
                let seconds = value.parse::<u64>().map_err(|_| Error::Usage)?;
                if !(1..=300).contains(&seconds) {
                    return Err(Error::Usage);
                }
                ttl = Some(Duration::from_secs(seconds));
            }
            "--socket" if options.socket.is_none() => {
                let path = flags
                    .next()
                    .filter(|p| !p.is_empty() && !p.starts_with('-'))
                    .ok_or(Error::Usage)?;
                options.socket = Some(path.into());
            }
            _ => return Err(Error::Usage),
        }
    }
    if !scoped {
        return Err(Error::Usage);
    }
    Ok(Invocation {
        name,
        options,
        ttl: ttl.ok_or(Error::Usage)?,
        command,
    })
}

pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    let invocation = parse(args).map_err(|error| error.to_string())?;
    let socket = resolve_socket(&invocation.options)?;
    let owner = person()?;
    execute(invocation, &socket, owner).map_err(|error| error.to_string())
}

fn supports(machine: &MachineInfo, name: &str) -> bool {
    machine.name == name && machine.sandbox && machine.guest_os == GuestOs::Linux
}

fn execute(invocation: Invocation<'_>, socket: &Path, owner: Owner) -> Result<ExitCode, Error> {
    let deadline = Instant::now() + invocation.ttl;
    let input = pipe_input()?;
    let name = invocation.name.as_str();
    let mut client = Client::connect(socket)?;
    let supported = client
        .list_machines()?
        .into_iter()
        .any(|m| supports(&m, name));
    if !supported {
        return Err(Error::Unsupported);
    }
    let folder = store::folder(&invocation.name)?;
    if metadata::read_in(&folder)?.boot != BootMetadata::LinuxFirecracker {
        return Err(Error::Unsupported);
    }
    let target = ClaimTarget::Machine {
        name: name.to_owned(),
    };
    let mut guard = client.claim_guard(target, owner, LeasePolicy::default())?;
    let id = guard.lease_id().ok_or(Error::Lease)?.clone();
    let client = guard.client();
    validate(&client.check_lease(&id)?, &id, name)?;
    remaining(deadline)?;
    eprintln!("Starting the sandbox for one command with a scoped token…");
    let machine = client.start(&id)?;
    if !supports(&machine, name) || machine.state != MachineState::Running {
        return Err(Error::Unsupported);
    }

    // Firecracker maps guest connections to CID 2, port P to agent.sock_P.
    // Never call prepare_runtime here, which would remove live sockets.
    let agent = display_socket(&invocation.name, &folder).with_file_name("agent.sock");
    let channel = Channel::bind(&agent)?;
    let mut runner = Client::connect(socket)?;
    let argv = channel.argv(invocation.command);
    let timeout = remaining(deadline)?.as_millis() as u64;
    eprintln!("Running with one token on stdin. Command output is suppressed.");
    let done = thread::scope(|scope| {
        let worker = scope.spawn(|| runner.agent_exec(&id, argv, None, timeout));
        let delivered = channel.deliver(
            input,
            deadline,
            || worker.is_finished(),
            || validate(&client.check_lease(&id)?, &id, name),
        );
        let result = worker.join().map_err(|_| Error::Receiver)?;
        delivered?;
        Ok::<_, Error>(result?)
    })?;
    guard.release()?;
    let status = done.status.and_then(|s| u8::try_from(s).ok());
    Ok(ExitCode::from(if done.timed_out {
        NO_STATUS
    } else {
        status.unwrap_or(NO_STATUS)
    }))
}

fn validate(lease: &LeaseInfo, id: &LeaseId, name: &str) -> Result<(), Error> {
    if lease.lease_id != *id
        || lease.machine != name
        || lease.role != LeaseRole::Driver
        || lease.paused_for_human.is_some()
        || lease.expires_in_seconds == 0
    {
        return Err(Error::Lease);
    }
    Ok(())
}

fn remaining(deadline: Instant) -> Result<Duration, Error> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.as_millis() == 0 {
        return Err(Error::Expired);
    }
    Ok(left)
}

#[allow(unsafe_code)]
fn user_id() -> libc::uid_t {
    // SAFETY: geteuid takes no arguments and has no preconditions.
    unsafe { libc::geteuid() }
}

#[allow(unsafe_code)]
fn verify_peer(stream: &UnixStream) -> Result<(), Error> {
    let mut peer = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let size = size_of::<libc::ucred>() as libc::socklen_t;
    let mut len = size;
    // SAFETY: std's peer_cred is unstable. The borrowed descriptor stays
    // open, and the writable ucred and length refer to live local variables.
    if unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &raw mut len,
        )
    } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    if len != size || peer.uid != user_id() || peer.pid <= 0 {
        return Err(Error::Receiver);
    }
    Ok(())
}

struct Channel {
    listener: UnixListener,
    path: PathBuf,
    port: u32,
    tag: String,
}

impl Drop for Channel {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Channel {
    fn bind(agent: &Path) -> Result<Self, Error> {
        let dir = fs::symlink_metadata(agent.parent().ok_or(Error::Unsupported)?)?;
        let socket = fs::symlink_metadata(agent)?;
        let uid = user_id();
        if !dir.is_dir()
            || dir.uid() != uid
            || dir.mode() & 0o077 != 0
            || !socket.file_type().is_socket()
            || socket.uid() != uid
        {
            return Err(Error::Unsupported);
        }
        // Public correlation only. The broker-approved receiver must reach
        // this runtime, even when two brokers have a sandbox of the same name.
        let port = 0x1000_0000 | (getrandom::u32().map_err(|_| Error::Receiver)? & 0x0fff_ffff);
        let mut tag = [0; 16];
        getrandom::fill(&mut tag).map_err(|_| Error::Receiver)?;
        let tag = format!("{:032x}", u128::from_be_bytes(tag));
        let path = agent.with_file_name(format!("agent.sock_{port}"));
        let listener = UnixListener::bind(&path)?;
        let channel = Self {
            listener,
            path,
            port,
            tag,
        };
        channel.listener.set_nonblocking(true)?;
        Ok(channel)
    }

    fn argv(&self, command: &[String]) -> Vec<String> {
        let mut argv = vec![
            "/usr/bin/python3".into(),
            "-ISB".into(),
            "-c".into(),
            RECEIVER.into(),
            self.port.to_string(),
            self.tag.clone(),
        ];
        argv.extend_from_slice(command);
        argv
    }

    fn deliver(
        self,
        input: File,
        deadline: Instant,
        finished: impl Fn() -> bool,
        mut check: impl FnMut() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let end = deadline.min(Instant::now() + HANDSHAKE);
        let mut stream = loop {
            remaining(end)?;
            if finished() {
                return Err(Error::Receiver);
            }
            match self.listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(error) => return Err(error.into()),
            }
        };
        verify_peer(&stream)?;
        let mut tag = [0; 32];
        read_exact(&mut stream, &mut tag, end)?;
        if tag != self.tag.as_bytes() {
            return Err(Error::Receiver);
        }
        drop(self); // No second connection, even on an ambiguous delivery.
        let token = Token::read(input, end)?;
        check()?;
        if finished() {
            return Err(Error::Receiver);
        }
        stream.set_write_timeout(Some(remaining(end)?))?;
        // A short write is a failed delivery. Do not retry after the check.
        if stream.write(&token.frame[..token.len])? != token.len {
            return Err(Error::Receiver);
        }
        drop(token);
        let mut ack = [0; 2];
        read_exact(&mut stream, &mut ack, end)?;
        if &ack != b"OK" {
            return Err(Error::Receiver);
        }
        check()?;
        stream.set_write_timeout(Some(remaining(end)?))?;
        stream.write_all(b"GO")?;
        Ok(())
    }
}

fn read_exact(
    stream: &mut UnixStream,
    mut target: &mut [u8],
    deadline: Instant,
) -> Result<(), Error> {
    while !target.is_empty() {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        let n = stream.read(target)?;
        if n == 0 {
            return Err(Error::Receiver);
        }
        target = &mut target[n..];
    }
    Ok(())
}

#[allow(unsafe_code)]
fn pipe_input() -> Result<File, Error> {
    let file = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    if !file.metadata()?.file_type().is_fifo() {
        return Err(Error::Input);
    }
    // SAFETY: scalar prctl arguments disable core dumps for this CLI only.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(file)
}

// No Debug, string conversion, resizing, buffered stdin or serialization.
// Two bytes of length, the token, an optional LF, and one overflow byte.
struct Token {
    frame: Box<[u8; MAX_TOKEN + 4]>,
    len: usize,
}

impl Drop for Token {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        for byte in self.frame.iter_mut() {
            // SAFETY: exclusive access to this live byte. Make the final
            // writes observable even though the allocation is about to go.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        // SAFETY: this is the same live allocation locked by Token::read.
        unsafe { libc::munlock(self.frame.as_ptr().cast(), self.frame.len()) };
    }
}

impl Token {
    #[allow(unsafe_code)]
    fn read(mut input: File, deadline: Instant) -> Result<Self, Error> {
        let frame = Box::new([0u8; MAX_TOKEN + 4]);
        // SAFETY: the allocation stays at this address until Token drops.
        // Fail before reading stdin if the host cannot keep it out of swap.
        if unsafe { libc::mlock(frame.as_ptr().cast(), frame.len()) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
        let mut token = Self { frame, len: 2 };
        let mut fd = libc::pollfd {
            fd: input.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            let ms = remaining(deadline)?.as_millis() as i32;
            // SAFETY: one initialized pollfd with a live descriptor. Limit
            // even a stalled producer, without changing shared pipe flags.
            match unsafe { libc::poll(&mut fd, 1, ms) } {
                -1 => return Err(io::Error::last_os_error().into()),
                0 => return Err(Error::Expired),
                _ => {}
            }
            let n = input.read(&mut token.frame[token.len..])?;
            if n == 0 {
                break;
            }
            token.len += n;
            if token.len == token.frame.len() {
                return Err(Error::Input);
            }
        }
        if token.frame[token.len - 1] == b'\n' {
            token.len -= 1;
        }
        let bytes = &token.frame[2..token.len];
        if bytes.is_empty() || bytes.len() > MAX_TOKEN || !bytes.iter().all(u8::is_ascii_graphic) {
            return Err(Error::Input);
        }
        let length = (bytes.len() as u16).to_be_bytes();
        token.frame[..2].copy_from_slice(&length);
        Ok(token)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "tests.rs"]
mod tests;
