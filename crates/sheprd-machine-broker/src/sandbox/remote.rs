//! Forward one trusted host's broker socket for one sandbox command.
//! Only the socket paths and host alias are arguments to ssh.

mod interrupt;

use std::{
    fs,
    io::{self, Read as _},
    os::unix::{fs::DirBuilderExt as _, net::UnixStream},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const HELP: &str = "Usage: sheprd-machine-broker sandbox remote HOST SOCKET SUBCOMMAND [ARGS...]
  HOST is a trusted Host alias in ~/.ssh/config with a known host key.
  SOCKET is the absolute path to the running broker's Unix socket on HOST.
  Commands: new, run, delete, stop, clone, template, import, diff, list, templates, task.
  Use run NAME -- COMMAND [ARG...] or task TEMPLATE [REPO] -- COMMAND [ARG...].
  REPO is a local checkout. Only --json is accepted before the guest command.
  Network, port forwarding and secrets are local only.";
const POLL: Duration = Duration::from_millis(20);
const START_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("{HELP}")]
    Usage,
    #[error("use a trusted Host alias listed directly in ~/.ssh/config")]
    Host,
    #[error("cannot read ~/.ssh/config: {0}")]
    Config(#[source] io::Error),
    #[error("use an absolute remote Unix socket path up to 103 bytes with simple path components")]
    Socket,
    #[error("unsupported remote sandbox command or option\n{HELP}")]
    Command,
    #[error("could not create a private SSH forwarding directory: {0}")]
    Directory(#[source] io::Error),
    #[error("could not start ssh: {0}")]
    Spawn(#[source] io::Error),
    #[error("ssh exited before forwarding the broker socket ({0})")]
    Exited(ExitStatus),
    #[error("timed out waiting for ssh to forward the broker socket")]
    Timeout,
    #[error("could not supervise the SSH tunnel: {0}")]
    Io(#[from] io::Error),
}

struct Remote<'a> {
    host: &'a str,
    socket: &'a str,
    action: &'a str,
    args: &'a [String],
}

impl<'a> Remote<'a> {
    fn parse(args: &'a [String]) -> Result<Self, Error> {
        let [host, socket, action, args @ ..] = args else {
            return Err(Error::Usage);
        };
        if host.len() > 253
            || !host
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !simple(host)
        {
            return Err(Error::Host);
        }
        // ':' would change the meaning of -L. Exclude expansions, quoting,
        // escapes, traversal and ambiguous components as well.
        if socket.len() > 103
            || !socket.strip_prefix('/').is_some_and(|path| {
                path.split('/')
                    .all(|part| !matches!(part, "" | "." | "..") && simple(part))
            })
        {
            return Err(Error::Socket);
        }
        let own = match action.as_str() {
            "run" | "task" => {
                let (own, command) = super::split_command(args);
                let names = own.iter().filter(|s| *s != "--json").count();
                if command.is_empty() || !(names == 1 || (action == "task" && names == 2)) {
                    return Err(Error::Usage);
                }
                own
            }
            "new" | "delete" | "stop" | "clone" | "template" | "import" | "diff" | "list"
            | "templates" => args,
            _ => return Err(Error::Command),
        };
        if own
            .iter()
            .any(|arg| arg.starts_with('-') && arg != "--json")
        {
            return Err(Error::Command);
        }
        Ok(Self {
            host,
            socket,
            action,
            args,
        })
    }

    fn forwarded(&self, local: &str) -> Vec<String> {
        // Always first, so no preceding flag can consume --socket as its
        // value and silently leave the command targeting the local broker.
        let mut args = vec![self.action.into(), "--socket".into(), local.into()];
        args.extend_from_slice(self.args);
        args
    }

    fn ssh(&self, local: &str) -> Command {
        let mut ssh = sheprd_client::new_command("ssh");
        ssh.stdin(Stdio::null())
            .stdout(Stdio::null())
            .env("SSH_ASKPASS_REQUIRE", "never")
            .args([
                "-N",
                "-T",
                "-a",
                "-x",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oUpdateHostKeys=no",
                "-oExitOnForwardFailure=yes",
                "-oConnectTimeout=10",
                "-oServerAliveInterval=10",
                "-oServerAliveCountMax=3",
                "-oStreamLocalBindMask=0177",
                "-oStreamLocalBindUnlink=no",
                "-oGSSAPIDelegateCredentials=no",
                "-oPermitLocalCommand=no",
                "-oRemoteCommand=none",
                // Never attach the forward to a master that outlives us.
                "-oControlMaster=no",
                "-oControlPath=none",
                "-oControlPersist=no",
                "-oForkAfterAuthentication=no",
                "-L",
            ])
            .arg(format!("{local}:{}", self.socket))
            .args(["--", self.host]);
        ssh
    }
}

fn simple(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

// Require the user to have named this destination explicitly. Leave all
// resolution, authentication and host key verification to OpenSSH.
fn configured(host: &str, config: impl io::Read) -> io::Result<bool> {
    const MAX_BYTES: u64 = 1024 * 1024;
    let mut text = String::new();
    if config.take(MAX_BYTES + 1).read_to_string(&mut text)? as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "SSH config exceeds 1 MiB",
        ));
    }
    Ok(text.lines().any(|line| {
        let mut words = line
            .split_ascii_whitespace()
            .take_while(|word| !word.starts_with('#'));
        words
            .next()
            .is_some_and(|key| key.eq_ignore_ascii_case("Host"))
            && words.clone().all(simple)
            && words.any(|word| word == host)
    }))
}

struct Tunnel {
    dir: String,
    local: String,
    child: Option<Child>,
}

impl Tunnel {
    fn private() -> io::Result<Self> {
        // A short, literal path also keeps TMPDIR out of ssh's -L grammar.
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(io::Error::other)?;
        let dir = format!("/tmp/sheprd-{:032x}", u128::from_ne_bytes(nonce));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self {
            local: format!("{dir}/broker.sock"),
            dir,
            child: None,
        })
    }

    fn start(&mut self, command: &mut Command, timeout: Duration) -> Result<(), Error> {
        let child = self.child.insert(command.spawn().map_err(Error::Spawn)?);
        let started = Instant::now();
        while interrupt::status().is_none() {
            if let Some(status) = child.try_wait()? {
                return Err(Error::Exited(status));
            }
            // bind precedes listen. Probe only the new local listener, never
            // replay a broker request in response to a connection failure.
            match UnixStream::connect(&self.local) {
                Ok(_) => return Ok(()),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) => {}
                Err(e) => return Err(e.into()),
            }
            if started.elapsed() >= timeout {
                return Err(Error::Timeout);
            }
            thread::sleep(POLL);
        }
        Ok(())
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.local);
        let _ = fs::remove_dir(&self.dir);
    }
}

pub(super) fn run(rest: &[String]) -> Result<ExitCode, String> {
    if matches!(rest, [flag] if matches!(flag.as_str(), "-h" | "--help" | "help")) {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    let remote = Remote::parse(rest).map_err(|e| e.to_string())?;
    let home = std::env::home_dir().ok_or_else(|| Error::Host.to_string())?;
    let config = home.join(".ssh/config");
    if !fs::File::open(config)
        .and_then(|file| configured(remote.host, file))
        .map_err(|e| Error::Config(e).to_string())?
    {
        return Err(Error::Host.to_string());
    }

    let _interrupt = interrupt::Interrupt::catch().map_err(|e| Error::Io(e).to_string())?;
    let tunnel = Tunnel::private().map_err(|e| Error::Directory(e).to_string())?;
    eprintln!("Connecting to the sandbox broker on {}…", remote.host);
    let ssh = remote.ssh(&tunnel.local);
    execute(&remote, tunnel, ssh)
}

fn execute(remote: &Remote<'_>, mut tunnel: Tunnel, mut ssh: Command) -> Result<ExitCode, String> {
    let ready = tunnel.start(&mut ssh, START_TIMEOUT);
    if let Some(code) = interrupt::status() {
        return Ok(code);
    }
    ready.map_err(|e| e.to_string())?;

    // A command can block on a long broker call. Keep the CLI thread free
    // to reap ssh and unlink its socket even when only the CLI is signalled.
    let args = remote.forwarded(&tunnel.local);
    let worker = thread::Builder::new()
        .spawn(move || super::run(&args))
        .map_err(|e| Error::Io(e).to_string())?;
    loop {
        if let Some(code) = interrupt::status() {
            return Ok(code);
        }
        if worker.is_finished() {
            return worker
                .join()
                .map_err(|_| "remote sandbox command panicked".to_owned())?;
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
