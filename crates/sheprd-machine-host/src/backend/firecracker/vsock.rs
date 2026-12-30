//! Reaching the agent in a sandbox. Firecracker puts the guest's vsock behind
//! a Unix socket on the host: a client names the guest port it wants on the
//! first line, and hears `OK` once the guest took the connection.

use crate::{Error, Result};
use sheprd_machine_protocol::PORT;
use std::{
    io::{self, ErrorKind, Read as _, Write as _},
    os::unix::net::UnixStream,
    path::Path,
    thread,
    time::{Duration, Instant},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(10);
/// `OK`, a port number, and a line end fit well within this.
const MAX_ANSWER: usize = 32;

/// Connects to the agent behind `socket`. It returns an error while the guest
/// is not listening yet.
pub fn connect(socket: &Path) -> io::Result<UnixStream> {
    connect_port(socket, PORT)
}

pub(super) fn connect_port(socket: &Path, port: u32) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(CONNECT_TIMEOUT))?;
    stream.set_write_timeout(Some(CONNECT_TIMEOUT))?;
    // Firecracker parses the connect line on the first readable event.
    // Formatting directly into the stream can split it across writes.
    stream.write_all(format!("CONNECT {port}\n").as_bytes())?;
    // One byte at a time: what follows the line is the agent's.
    let mut answer = Vec::new();
    let mut byte = [0];
    while answer.len() < MAX_ANSWER {
        stream.read_exact(&mut byte)?;
        if byte == *b"\n" {
            break;
        }
        answer.push(byte[0]);
    }
    if !answer.starts_with(b"OK ") {
        return Err(io::Error::new(
            ErrorKind::ConnectionRefused,
            "Firecracker did not connect to the agent",
        ));
    }
    Ok(stream)
}

/// Waits until the agent takes connections. `ended` says why the guest is
/// gone, if it is.
pub fn wait(socket: &Path, limit: Duration, ended: impl Fn() -> Option<String>) -> Result<()> {
    let deadline = Instant::now() + limit;
    loop {
        let error = match connect(socket) {
            Ok(_) => return Ok(()),
            Err(error) => error,
        };
        if let Some(reason) = ended() {
            return Err(Error::Framework(reason));
        }
        if Instant::now() >= deadline {
            return Err(Error::Framework(format!(
                "the sandbox did not answer within {} seconds: {error}",
                limit.as_secs()
            )));
        }
        thread::sleep(RETRY);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead as _, BufReader},
        os::unix::net::UnixListener,
    };

    /// Answers one connection with `answer`, returning what was asked.
    fn serve(socket: &Path, answer: &'static [u8]) -> thread::JoinHandle<String> {
        let listener = UnixListener::bind(socket).unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut asked)
                .unwrap();
            stream.write_all(answer).unwrap();
            asked
        })
    }

    #[test]
    fn asks_for_the_agents_port_and_leaves_its_bytes_unread() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("agent.sock");
        let served = serve(&socket, b"OK 1073741824\nhello");
        let mut stream = connect(&socket).unwrap();
        let mut rest = String::new();
        stream.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "hello");
        assert_eq!(served.join().unwrap(), "CONNECT 7470\n");
    }

    #[test]
    fn a_closed_connection_or_another_answer_is_an_error() {
        for answer in [&b""[..], b"NO\n", &[b'x'; 64]] {
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("agent.sock");
            let served = serve(&socket, answer);
            assert!(connect(&socket).is_err());
            served.join().unwrap();
        }
    }

    #[test]
    fn waiting_ends_with_the_guest_or_the_time() {
        let missing = Path::new("/nonexistent/agent.sock");
        let ended = wait(missing, Duration::from_secs(60), || Some("gone".into()));
        assert!(ended.unwrap_err().to_string().contains("gone"));
        assert!(wait(missing, Duration::ZERO, || None).is_err());
    }
}
