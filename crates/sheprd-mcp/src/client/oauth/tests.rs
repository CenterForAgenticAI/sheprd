//! Sign-ins against real loopback HTTP servers.
#![allow(clippy::unwrap_used)]
mod callback;
mod discovery;
mod page;
mod token;

use super::*;
use serde_json::json;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Debug)]
struct Request {
    /// Method and target, such as `GET /mcp`.
    line: String,
    headers: HashMap<String, String>,
    body: String,
}

impl Request {
    fn form(&self) -> HashMap<String, String> {
        url::form_urlencoded::parse(self.body.as_bytes())
            .into_owned()
            .collect()
    }
}

/// Status, extra header lines, and body.
type Answer = (u16, String, String);

fn ok(body: Value) -> Answer {
    (200, String::new(), body.to_string())
}

fn missing() -> Answer {
    (404, String::new(), "not found".into())
}

struct Site {
    base: String,
    seen: Arc<Mutex<Vec<Request>>>,
}

impl Site {
    /// Serves `answer(base, request)` until the test process ends.
    fn new(answer: impl Fn(&str, &Request) -> Answer + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (own, log) = (base.clone(), Arc::clone(&seen));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Some(request) = read(&stream) else {
                    continue;
                };
                log.lock().unwrap().push(request.clone());
                let (status, headers, body) = answer(&own, &request);
                let _ = write!(
                    &stream,
                    "HTTP/1.1 {status} X\r\n{headers}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self { base, seen }
    }

    fn mcp(&self) -> String {
        format!("{}/mcp", self.base)
    }

    fn requests(&self) -> Vec<Request> {
        self.seen.lock().unwrap().clone()
    }

    fn lines(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.line).collect()
    }

    fn sent(&self, line: &str) -> Request {
        let mut found = self.requests().into_iter().filter(|r| r.line == line);
        found.next_back().unwrap()
    }
}

fn read(stream: &TcpStream) -> Option<Request> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let line = line.rsplit_once(" HTTP/")?.0.to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let Some((name, value)) = header.trim().split_once(':') else {
            break;
        };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let length = headers
        .get("content-length")
        .map_or(0, |n| n.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        line,
        headers,
        body: String::from_utf8(body).unwrap(),
    })
}

/// Authorization server metadata, with `extra` fields over the usual ones.
fn described(issuer: &str, extra: Value) -> Value {
    let mut document = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/auth"),
        "token_endpoint": format!("{issuer}/token"),
        "registration_endpoint": format!("{issuer}/register"),
    });
    for (key, value) in extra.as_object().unwrap() {
        document[key] = value.clone();
    }
    document
}

/// A server with resource metadata at the path, and `extra` server metadata.
fn usual(extra: Value) -> Site {
    Site::new(move |base, request| match request.line.as_str() {
        "GET /mcp" | "POST /mcp" => (401, String::new(), String::new()),
        "GET /.well-known/oauth-protected-resource/mcp" => ok(json!({
            "resource": format!("{base}/mcp"),
            "authorization_servers": [base],
            "scopes_supported": ["read", "write"],
        })),
        "GET /.well-known/oauth-authorization-server" => ok(described(base, extra.clone())),
        "POST /register" => ok(json!({ "client_id": "registered" })),
        "POST /token" => ok(json!({
            "access_token": "access", "refresh_token": "refresh", "expires_in": "3600"
        })),
        _ => missing(),
    })
}

fn params(pending: &PendingOAuth) -> HashMap<String, String> {
    url::Url::parse(&pending.authorize_url)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

/// An app with a free callback port, so tests can run side by side.
fn app(id: &str) -> App {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    App {
        client_id: Some(id.into()),
        callback_url: Some(format!("http://127.0.0.1:{port}/callback")),
        ..App::default()
    }
}

/// Signs in as the app does. Another test may hold the port [`app`] picked for
/// a moment; a busy port fails before any request, so trying again is safe.
fn sign_in(endpoint: &str, app: &App, step_up: Option<&str>) -> Result<PendingOAuth> {
    let start = Instant::now();
    loop {
        match super::sign_in(endpoint, app, step_up) {
            Err(Error::CallbackBusy(_)) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// Sends the browser back with `query` and this sign-in's state.
fn visit(pending: &PendingOAuth, query: &str) -> std::thread::JoinHandle<String> {
    let params = params(pending);
    let url = url::Url::parse(&params["redirect_uri"]).unwrap();
    let request = format!(
        "GET {}?{query}&state={} HTTP/1.1\r\n\r\n",
        url.path(),
        params["state"]
    );
    std::thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap())).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut page = String::new();
        let _ = stream.read_to_string(&mut page);
        page
    })
}

fn finish(pending: PendingOAuth, query: &str) -> Result<SavedCredential> {
    let browser = visit(&pending, query);
    let result = pending
        .with_error_grace(Duration::ZERO)
        .wait_and_exchange(|| false);
    browser.join().unwrap();
    result
}

fn message(error: Error) -> String {
    match error {
        Error::OAuth(message) => message,
        error => panic!("expected an OAuth error, got {error:?}"),
    }
}
