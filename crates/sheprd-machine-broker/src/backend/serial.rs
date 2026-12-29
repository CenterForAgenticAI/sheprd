//! QEMU forwards one virtio port to a single host connection per boot.
//! The guest reads the next request only after writing the previous reply.
use crate::{Error, Result};
use sheprd_machine_host::Name;
use std::{
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Mutex, TryLockError},
};

pub(super) struct Serial {
    path: PathBuf,
    socket: Mutex<Option<UnixStream>>,
}

impl Serial {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            socket: Mutex::new(None),
        }
    }

    /// Never queue input behind a command that may outlive the caller's
    /// timeout. Shutdown does not acquire this lock. Stopping QEMU closes
    /// the peer and wakes any exchange already reading from it.
    pub(super) fn exchange<T>(
        &self,
        name: &Name,
        exchange: impl FnOnce(UnixStream) -> Result<T>,
    ) -> Result<T> {
        let mut slot = match self.socket.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::WouldBlock) => {
                return Err(Error::Busy(format!(
                    "guest agent on {} is busy, retry when the current request ends",
                    name.as_str()
                )));
            }
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
        };
        let socket = match slot.take() {
            Some(socket) => socket,
            None => UnixStream::connect(&self.path).map_err(|error| Error::AgentUnreachable {
                machine: name.as_str().to_owned(),
                reason: error.to_string(),
            })?,
        };
        // A failed exchange can leave a partial frame. Only keep a stream
        // that completed successfully, and never replay a failed request.
        let reply = exchange(socket.try_clone()?)?;
        *slot = Some(socket);
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Error, Result, backend::serial::Serial, guest_io};
    use sheprd_machine_host::Name;
    use sheprd_machine_protocol::{Request, read_reply};
    use std::{
        io::{self, Write},
        os::unix::net::{UnixListener, UnixStream},
        thread,
        time::Duration,
    };

    fn accept(listener: &UnixListener) -> io::Result<UnixStream> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};

        let timeout = Timespec {
            tv_sec: 5,
            tv_nsec: 0,
        };
        if poll(&mut [PollFd::new(listener, PollFlags::IN)], Some(&timeout))? == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let (peer, _) = listener.accept()?;
        peer.set_read_timeout(Some(Duration::from_secs(5)))?;
        Ok(peer)
    }

    fn finish<T>(worker: thread::ScopedJoinHandle<'_, T>) -> T {
        worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }

    #[test]
    fn serial_rejects_overlap_until_the_whole_reply_and_reuses_the_connection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&path)?;
        let serial = Serial::new(path);
        let name = Name::try_from("sandbox".to_owned())?;
        let call = |request: Request| {
            serial.exchange(&name, |socket| guest_io::request(&name, socket, &request))
        };
        thread::scope(|scope| -> Result<()> {
            let exec = scope.spawn(|| {
                call(Request::Exec {
                    argv: vec!["true".into()],
                    cwd: None,
                    timeout_ms: 1000,
                })
            });
            let mut peer = accept(&listener)?;
            // No further connection can succeed, even if the OS backlog
            // would have accepted a second client while the first is active.
            drop(listener);
            let body = read_reply(&peer)?;
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).map_err(io::Error::other)?["op"],
                "exec"
            );
            peer.write_all(b"\0\0\0\x07{\"n\":")?;
            assert!(matches!(call(Request::Screenshot), Err(Error::Busy(_))));
            peer.write_all(b"1}")?;
            assert_eq!(finish(exec)?["n"], 1);

            let hello = scope.spawn(|| call(Request::Hello));
            assert_eq!(read_reply(&peer)?, br#"{"op":"hello"}"#);
            peer.write_all(b"\0\0\0\x07{\"n\":2}")?;
            assert_eq!(finish(hello)?["n"], 2);
            Ok(())
        })
    }

    #[test]
    fn serial_peer_shutdown_interrupts_a_partial_reply_without_replaying_input() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&path)?;
        let serial = Serial::new(path);
        let name = Name::try_from("sandbox".to_owned())?;
        let call = |request: Request| {
            serial.exchange(&name, |socket| guest_io::request(&name, socket, &request))
        };
        thread::scope(|scope| -> Result<()> {
            let input = scope.spawn(|| {
                call(Request::Type {
                    text: "once".into(),
                })
            });
            let mut peer = accept(&listener)?;
            let _ = read_reply(&peer)?;
            peer.write_all(b"\0\0")?;
            drop(peer);
            assert!(matches!(finish(input), Err(Error::AgentUnreachable { .. })));
            let hello = scope.spawn(|| call(Request::Hello));
            let mut next = accept(&listener)?;
            assert_eq!(read_reply(&next)?, br#"{"op":"hello"}"#);
            next.write_all(b"\0\0\0\x02{}")?;
            assert_eq!(finish(hello)?, serde_json::json!({}));
            Ok(())
        })
    }
}
