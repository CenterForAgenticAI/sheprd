//! One absolute deadline across the entire agent exchange. A partial frame
//! must never buy the guest another full timeout.
use crate::{Error, Result};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use sheprd_machine_broker_client::protocol::MAX_EXEC_TIMEOUT_MS;
use sheprd_machine_host::Name;
use sheprd_machine_protocol::{self as wire, Request};
use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

struct Exchange {
    socket: UnixStream,
    deadline: Instant,
    write_deadline: Instant,
}

impl Exchange {
    fn new(socket: UnixStream, allowance: Duration, slack: Duration) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let write_deadline = Instant::now() + slack;
        Ok(Self {
            socket,
            deadline: write_deadline + allowance,
            write_deadline,
        })
    }

    // A guest can close as soon as it sends its reply. On macOS changing
    // SO_RCVTIMEO then fails even when the entire frame is still buffered.
    fn transfer(
        &self,
        deadline: Instant,
        interest: PollFlags,
        mut attempt: impl FnMut(&UnixStream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match attempt(&self.socket) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                result => return result,
            }
            let timeout = Timespec::try_from(left).map_err(|_| io::ErrorKind::InvalidInput)?;
            poll(&mut [PollFd::new(&self.socket, interest)], Some(&timeout))?;
        }
    }
}

impl Read for Exchange {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.transfer(self.deadline, PollFlags::IN, |mut s| s.read(buf))
    }
}

impl Write for Exchange {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.transfer(self.write_deadline, PollFlags::OUT, |mut s| s.write(buf))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

pub(crate) const AGENT_SLACK: Duration = Duration::from_secs(20);

pub(crate) fn allowance(request: &Request) -> Duration {
    match request {
        Request::Exec { timeout_ms, .. } => {
            Duration::from_millis((*timeout_ms).min(MAX_EXEC_TIMEOUT_MS))
        }
        other => other.posting_time(),
    }
}

pub(crate) fn request(
    name: &Name,
    socket: UnixStream,
    request: &Request,
) -> Result<serde_json::Value> {
    request_until(name, socket, request, None)
}

pub(crate) fn request_until(
    name: &Name,
    socket: UnixStream,
    request: &Request,
    write_by: Option<Instant>,
) -> Result<serde_json::Value> {
    let bytes = Exchange::new(socket, allowance(request), AGENT_SLACK)
        .map_err(wire::Error::Io)
        .and_then(|mut stream| {
            if let Some(limit) = write_by {
                stream.write_deadline = stream.write_deadline.min(limit);
            }
            wire::exchange(stream, request)
        })
        .map_err(|error| Error::AgentUnreachable {
            machine: name.as_str().to_owned(),
            reason: error.to_string(),
        })?;
    serde_json::from_slice(&bytes).map_err(|error| Error::AgentRefused {
        message: format!("invalid agent JSON reply: {error}"),
    })
}

#[cfg(test)]
mod tests {
    use crate::guest_io::Exchange;
    use std::{
        io::{self, Read, Write},
        os::unix::net::UnixStream,
        time::{Duration, Instant},
    };

    #[test]
    fn offline_read_drains_a_complete_frame_after_guest_exit()
    -> Result<(), Box<dyn std::error::Error>> {
        let (socket, mut guest) = UnixStream::pair()?;
        let io = Exchange::new(socket, Duration::ZERO, Duration::from_secs(1))?;
        guest.write_all(b"\0\0\0\x02{}")?;
        drop(guest);
        assert_eq!(sheprd_machine_protocol::read_reply(io)?, b"{}");
        Ok(())
    }

    #[test]
    fn offline_read_times_out_on_an_incomplete_frame() -> io::Result<()> {
        let (socket, mut guest) = UnixStream::pair()?;
        let mut io = Exchange::new(socket, Duration::ZERO, Duration::from_millis(30))?;
        guest.write_all(b"a")?;
        assert!(
            io.read_exact(&mut [0; 2])
                .is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
        );
        Ok(())
    }

    #[test]
    fn offline_deadline_covers_partial_frames_even_with_buffered_data() -> io::Result<()> {
        let (socket, mut guest) = UnixStream::pair()?;
        let mut io = Exchange::new(socket, Duration::ZERO, Duration::from_secs(1))?;
        guest.write_all(b"ab")?;
        io.read_exact(&mut [0])?;
        io.deadline = Instant::now();
        assert!(
            io.read(&mut [0])
                .is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
        );
        io.write_deadline = Instant::now();
        assert!(
            io.write(b"c")
                .is_err_and(|e| e.kind() == io::ErrorKind::TimedOut)
        );
        Ok(())
    }
}
