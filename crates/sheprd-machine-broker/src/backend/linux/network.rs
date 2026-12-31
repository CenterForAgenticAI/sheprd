//! Linux keeps the grant in the running VM's broker, never in the bundle,
//! guest, image, snapshot or a file that could outlive a boot.

mod grant;
mod policy;
mod proxy;
mod resolve;
#[cfg(test)]
mod tests;
mod tls;

use policy::Policy;
use sheprd_machine_host::Name;
use std::{
    fs,
    io::{self, ErrorKind},
    net::Shutdown,
    os::{
        fd::{AsRawFd, RawFd},
        unix::{
            fs::{FileTypeExt, MetadataExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_CONNECTIONS: usize = 16;
const MAX_STARTS_PER_SECOND: usize = 64;
const VSOCK_SUFFIX: &str = "_7471";

pub(super) struct Network {
    stop: UnixStream,
    worker: Option<JoinHandle<()>>,
}

impl Network {
    pub(super) fn start(name: &Name, agent: &Path) -> io::Result<Self> {
        let control = grant::listen(name)?;
        let (stop, shutdown) = UnixStream::pair()?;
        let agent = agent.to_path_buf();
        let worker = thread::Builder::new()
            .name("sandbox-network".into())
            .spawn(move || {
                if let Err(error) = serve(control, shutdown, &agent) {
                    tracing::warn!(%error, "sandbox proxy stopped");
                }
            })?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(Shutdown::Both);
        // Wait for socket removal before the runtime directory goes away.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn serve(control: UnixListener, shutdown: UnixStream, agent: &Path) -> io::Result<()> {
    let mut active: Option<Proxy> = None;
    loop {
        let listener = active.as_ref().map_or(-1, |p| p.listener.as_raw_fd());
        let mut fds = [
            input(shutdown.as_raw_fd()),
            input(control.as_raw_fd()),
            input(listener),
        ];
        if let Err(error) = poll(&mut fds, -1) {
            if error.kind() == ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if fds[0].revents != 0 {
            return Ok(());
        }
        if fds[1].revents != 0 {
            let (stream, _) = control.accept()?;
            // A control client cannot hold up the guest or shutdown indefinitely.
            let _ = grant::handle(stream, |change| {
                if let Some(policy) = change {
                    drop(active.take());
                    if policy != Policy::Offline {
                        active = Some(Proxy::bind(agent, policy)?);
                    }
                }
                Ok(active
                    .as_ref()
                    .map_or(Policy::Offline, |p| (*p.policy).clone()))
            });
            // A change may have invalidated the old listener.
            continue;
        }
        if fds[2].revents != 0
            && let Some(proxy) = &mut active
        {
            proxy.accept()?;
        }
    }
}

struct Proxy {
    listener: UnixListener,
    firecracker: u32,
    window: Instant,
    starts: usize,
    path: PathBuf,
    policy: Arc<Policy>,
    cancel: UnixStream,
    shutdown: Arc<UnixStream>,
    workers: Vec<JoinHandle<()>>,
}

impl Proxy {
    fn bind(agent: &Path, policy: Policy) -> io::Result<Self> {
        let parent = agent.parent().ok_or(ErrorKind::InvalidInput)?;
        let meta = fs::symlink_metadata(parent)?;
        if !meta.is_dir()
            || meta.mode() & 0o077 != 0
            || meta.uid() != grant::uid()
            || !fs::symlink_metadata(agent)?.file_type().is_socket()
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut path = agent.as_os_str().to_owned();
        path.push(VSOCK_SUFFIX);
        let path = PathBuf::from(path);
        let (cancel, shutdown) = UnixStream::pair()?;
        // A replacement VM using this runtime directory cannot borrow an
        // old grant while the broker is still noticing the previous exit.
        let firecracker = grant::peer(&UnixStream::connect(agent)?)?;
        let listener = bind_proxy(&path)?;
        Ok(Self {
            listener,
            firecracker,
            window: Instant::now(),
            starts: 0,
            path,
            policy: Arc::new(policy),
            cancel,
            shutdown: Arc::new(shutdown),
            workers: Vec::new(),
        })
    }

    fn accept(&mut self) -> io::Result<()> {
        let (guest, _) = self.listener.accept()?;
        if grant::peer(&guest)? != self.firecracker {
            return Ok(());
        }
        if self.window.elapsed() >= Duration::from_secs(1) {
            self.window = Instant::now();
            self.starts = 0;
        }
        self.workers.retain(|worker| !worker.is_finished());
        if self.workers.len() >= MAX_CONNECTIONS || self.starts >= MAX_STARTS_PER_SECOND {
            return Ok(());
        }
        self.starts += 1;
        let cancel = Arc::clone(&self.shutdown);
        let policy = Arc::clone(&self.policy);
        let worker = thread::Builder::new()
            .name("sandbox-egress".into())
            .spawn(move || proxy::serve(guest, &policy, &cancel))?;
        self.workers.push(worker);
        Ok(())
    }
}

// A killed broker can leave a socket node behind. Only reclaim our own
// dead socket in the already checked private directory.
fn bind_proxy(path: &Path) -> io::Result<UnixListener> {
    match UnixListener::bind(path) {
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            let meta = fs::symlink_metadata(path)?;
            if meta.file_type().is_socket()
                && meta.uid() == grant::uid()
                && UnixStream::connect(path)
                    .is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused)
            {
                fs::remove_file(path)?;
                return UnixListener::bind(path);
            }
            Err(error)
        }
        result => result,
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = self.cancel.shutdown(Shutdown::Both);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn input(fd: RawFd) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}

#[allow(unsafe_code)]
fn poll(fds: &mut [libc::pollfd], timeout: i32) -> io::Result<()> {
    // SAFETY: poll has no safe std equivalent. It only writes revents into
    // these initialized entries, whose owners stay alive through the call.
    match unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Err(ErrorKind::TimedOut.into()),
        _ => Ok(()),
    }
}

fn wait(cancel: &UnixStream, fds: &mut [libc::pollfd], deadline: Instant) -> io::Result<()> {
    fds[0] = input(cancel.as_raw_fd());
    let left = deadline
        .checked_duration_since(Instant::now())
        .ok_or(ErrorKind::TimedOut)?;
    poll(fds, left.as_millis().min(i32::MAX as u128) as i32)?;
    if fds[0].revents != 0 {
        return Err(ErrorKind::Interrupted.into());
    }
    Ok(())
}
