//! The loopback address a browser returns to with the authorization code.
use super::{
    Error, OAUTH_TIMEOUT, Result,
    page::{Outcome, ReturnPage, plain},
};
use std::{
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    time::{Duration, Instant},
};
use url::Url;

/// Room for a long code beside the state and whatever else a server adds.
const REQUEST_LIMIT: usize = 16 * 1024;

pub(super) struct Listener {
    sockets: Vec<TcpListener>,
    pub redirect_uri: String,
    path: String,
}

/// What the callback must carry to belong to this sign-in.
pub(super) struct Expected {
    pub state: String,
    /// The authorization server, when it named itself (RFC 9207).
    pub issuer: Option<String>,
    pub issuer_required: bool,
}

impl Expected {
    pub(super) fn allows_issuer(&self, issuer: Option<&str>) -> bool {
        match (issuer, &self.issuer) {
            (Some(issuer), Some(expected)) => issuer == expected,
            (None, _) => !self.issuer_required,
            // Nothing to compare with: the person typed the endpoints.
            (Some(_), None) => true,
        }
    }
}

impl Listener {
    /// Listens at `callback`, or on a free port without one.
    pub(super) fn bind(callback: Option<&str>) -> Result<Self> {
        let Some(raw) = callback else {
            let socket = listen((Ipv4Addr::LOCALHOST, 0).into()).map_err(unavailable)?;
            let port = socket.local_addr().map_err(unavailable)?.port();
            return Ok(Self {
                sockets: vec![socket],
                redirect_uri: format!("http://127.0.0.1:{port}/callback"),
                path: "/callback".into(),
            });
        };
        let Address { port, path, name } = parse(raw)?;
        let busy = |e: std::io::Error| match e.kind() {
            ErrorKind::AddrInUse => Error::CallbackBusy(port),
            _ => unavailable(e),
        };
        let mut sockets = vec![listen((Ipv4Addr::LOCALHOST, port).into()).map_err(busy)?];
        if name {
            // Browsers may try ::1 first. Without IPv6 they fall back, but
            // another app listening there would be handed the code.
            match listen((Ipv6Addr::LOCALHOST, port).into()) {
                Ok(socket) => sockets.push(socket),
                Err(e) if e.kind() == ErrorKind::AddrInUse => return Err(busy(e)),
                Err(_) => {}
            }
        }
        Ok(Self {
            sockets,
            // Exactly as registered: servers compare it as text.
            redirect_uri: raw.trim().to_owned(),
            path,
        })
    }

    /// Whether Sheprd's published client metadata lists this address. Any
    /// port matches on loopback (RFC 8252).
    pub(super) fn published(&self) -> bool {
        self.redirect_uri.starts_with("http://127.0.0.1:") && self.path == "/callback"
    }

    /// Waits for the code, and returns the browser that brought it, still
    /// waiting for its page. `grace` is how long one may still follow an error.
    pub(super) fn wait(
        &self,
        expected: &Expected,
        page: &ReturnPage,
        grace: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<(String, TcpStream)> {
        let mut deadline = Instant::now() + OAUTH_TIMEOUT;
        let mut refused: Option<String> = None;
        loop {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(refused.map_or(Error::OAuthTimeout, Error::OAuth));
            }
            let mut idle = true;
            for socket in &self.sockets {
                let mut stream = match socket.accept() {
                    Ok((stream, _)) => stream,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
                    Err(e) => return Err(Error::OAuth(format!("callback accept failed: {e}"))),
                };
                idle = false;
                match handle(&mut stream, &self.path, expected, page)? {
                    Callback::Code(code) => return Ok((code, stream)),
                    Callback::Refused(error) if refused.is_none() => {
                        deadline = deadline.min(Instant::now() + grace);
                        refused = Some(error);
                    }
                    Callback::Refused(_) | Callback::Ignored => {}
                }
            }
            if idle {
                std::thread::sleep(Duration::from_millis(80));
            }
        }
    }
}

struct Address {
    port: u16,
    path: String,
    /// `localhost`, which can also mean ::1.
    name: bool,
}

/// Checks a callback address before it is saved or used.
pub fn validate_callback_url(raw: &str) -> Result<()> {
    parse(raw).map(|_| ())
}

fn parse(raw: &str) -> Result<Address> {
    let raw = raw.trim();
    let url = Url::parse(raw).map_err(|_| Error::InvalidCallback)?;
    // Read the authority as typed: a parsed URL accepts other spellings of
    // these hosts, and hides a port of 80.
    let (name, rest) = if let Some(rest) = raw.strip_prefix("http://127.0.0.1:") {
        (false, rest)
    } else if let Some(rest) = raw.strip_prefix("http://localhost:") {
        (true, rest)
    } else {
        return Err(Error::InvalidCallback);
    };
    let digits = rest.split('/').next().unwrap_or("");
    let port = digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| digits.parse::<u16>().ok())
        .flatten()
        .filter(|port| *port != 0)
        .ok_or(Error::InvalidCallback)?;
    if raw
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\'))
    {
        return Err(Error::InvalidCallback);
    }
    Ok(Address {
        port,
        path: url.path().to_owned(),
        name,
    })
}

fn listen(address: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = TcpListener::bind(address)?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

fn unavailable(e: std::io::Error) -> Error {
    Error::OAuth(format!("cannot listen for the sign-in: {e}"))
}

/// What one request to the loopback listener carried.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Callback {
    /// An authorization code for this sign-in. The browser has no answer yet.
    Code(String),
    /// An error from the authorization server, which a code may still follow.
    Refused(String),
    /// A request for another path, such as `/favicon.ico`.
    Ignored,
}

pub(super) fn handle(
    stream: &mut TcpStream,
    expected_path: &str,
    expected: &Expected,
    page: &ReturnPage,
) -> Result<Callback> {
    // On macOS an accepted socket inherits the listener's nonblocking
    // mode. The browser can connect before any request bytes are ready.
    let timeout = Duration::from_secs(2);
    stream.set_nonblocking(false).map_err(Error::Read)?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(Error::Read)?;
    let deadline = Instant::now() + timeout;
    let mut buf = vec![0u8; REQUEST_LIMIT];
    let mut used = 0;
    let req = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || used == buf.len() {
            return Ok(Callback::Ignored);
        }
        stream
            .set_read_timeout(Some(remaining))
            .map_err(Error::Read)?;
        let n = match stream.read(&mut buf[used..]) {
            Ok(0) | Err(_) => return Ok(Callback::Ignored),
            Ok(n) => n,
        };
        if let Some(end) = buf[used..used + n].iter().position(|&b| b == b'\n') {
            break std::str::from_utf8(&buf[..used + end]).unwrap_or("");
        }
        used += n;
    };
    let target = req.split_whitespace().nth(1).unwrap_or("/");
    let parsed = Url::parse(&format!("http://127.0.0.1{target}"))
        .ok()
        .filter(|url| {
            target.starts_with('/') && url.path() == expected_path && url.query().is_some()
        });
    let Some(parsed) = parsed else {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        return Ok(Callback::Ignored);
    };
    let param = |name: &str| {
        parsed
            .query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if param("state").as_deref() != Some(expected.state.as_str()) {
        page.send(stream, &Outcome::Expired);
        return Ok(Callback::Ignored);
    }
    // Before anything else it says, errors included: another server's answer
    // must be neither used nor shown.
    if !expected.allows_issuer(param("iss").as_deref()) {
        page.send(stream, &Outcome::Failed(page.text.other_server.clone()));
        return Ok(Callback::Refused(
            "another authorization server answered".into(),
        ));
    }
    if let Some(error) = param("error") {
        let description = param("error_description").filter(|d| !d.trim().is_empty());
        let declined = error == "access_denied";
        let words = match &description {
            Some(description) => format!("{error}: {}", description.trim()),
            None => error,
        };
        // The code may still arrive, from another tab, so answer this one now.
        page.send(
            stream,
            &if declined {
                Outcome::Declined(description)
            } else {
                Outcome::Failed(words.clone())
            },
        );
        return Ok(Callback::Refused(plain(&words)));
    }
    let Some(code) = param("code").filter(|s| !s.is_empty()) else {
        page.send(stream, &Outcome::Failed(page.text.no_token.clone()));
        return Err(Error::OAuth("missing authorization code".into()));
    };
    Ok(Callback::Code(code))
}
