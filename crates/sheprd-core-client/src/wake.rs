//! Wakes the connection worker out of an idle socket wait when a frame is
//! queued to write, so typed keys go out immediately instead of waiting for
//! `SO_RCVTIMEO`.

#[cfg(not(unix))]
pub(crate) use fallback::{Wait, Wake, pair};
#[cfg(unix)]
pub(crate) use unix::{Wait, Wake, pair};

#[cfg(unix)]
mod unix {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::{
        io::{self, Read, Write},
        os::{fd::BorrowedFd, unix::net::UnixStream},
        sync::Arc,
        time::Duration,
    };

    /// Non-blocking wake pair: a full buffer already holds a pending wake, and
    /// draining never blocks the worker.
    pub(crate) fn pair() -> io::Result<(Wake, Wait)> {
        let (wake, wait) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        wait.set_nonblocking(true)?;
        Ok((Wake(Arc::new(wake)), Wait(wait)))
    }

    #[derive(Clone)]
    pub(crate) struct Wake(Arc<UnixStream>);

    impl Wake {
        pub(crate) fn wake(&self) {
            let _ = (&*self.0).write(&[1]);
        }
    }

    pub(crate) struct Wait(UnixStream);

    impl Wait {
        /// Blocks until `fd` is readable/closed, a wake arrives, or `timeout`
        /// passes. Returns whether `fd` is ready to read.
        pub(crate) fn wait(&self, fd: BorrowedFd<'_>, timeout: Duration) -> io::Result<bool> {
            let timeout = Timespec::try_from(timeout).unwrap_or(Timespec {
                tv_sec: i64::MAX,
                tv_nsec: 0,
            });
            let mut fds = [
                PollFd::new(&fd, PollFlags::IN),
                PollFd::new(&self.0, PollFlags::IN),
            ];
            match poll(&mut fds, Some(&timeout)) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => return Ok(false),
                Err(error) => return Err(io::Error::from(error)),
            }
            let readable = !fds[0].revents().is_empty();
            if !fds[1].revents().is_empty() {
                self.drain()?;
            }
            Ok(readable)
        }

        fn drain(&self) -> io::Result<()> {
            let mut buf = [0; 64];
            loop {
                match (&self.0).read(&mut buf) {
                    Ok(0) => return Ok(()),
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
}

#[cfg(not(unix))]
mod fallback {
    use std::io;

    pub(crate) fn pair() -> io::Result<(Wake, Wait)> {
        Ok((Wake, Wait))
    }

    #[derive(Clone)]
    pub(crate) struct Wake;

    impl Wake {
        pub(crate) fn wake(&self) {}
    }

    pub(crate) struct Wait;
}
