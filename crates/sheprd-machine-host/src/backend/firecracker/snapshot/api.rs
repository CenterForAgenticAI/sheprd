//! The small part of Firecracker's HTTP API needed for a boot template.
//! A call owns its connection and is never retried after sending anything.

use super::{FirecrackerProcess, config};
use crate::{Error, Result, store};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    os::unix::net::UnixStream,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Api<'a> {
    pub socket: &'a Path,
    pub process: &'a FirecrackerProcess,
}

impl Api<'_> {
    pub fn capture(&self, dir: &Path) -> Result<()> {
        self.call("PATCH", "/vm", json!({"state": "Paused"}))?;
        self.call(
            "PUT",
            "/snapshot/create",
            json!({
                "snapshot_type": "Full",
                "snapshot_path": config::text(&dir.join("state"))?,
                "mem_file_path": config::text(&dir.join("memory"))?,
            }),
        )
    }

    pub fn load(&self, dir: &Path, agent: &Path, disks: &config::Disks<'_>) -> Result<()> {
        self.call(
            "PUT",
            "/snapshot/load",
            json!({
                "snapshot_path": config::text(&dir.join("state"))?,
                "mem_backend": {
                    "backend_type": "File",
                    "backend_path": config::text(&dir.join("memory"))?,
                },
                "vsock_override": {"uds_path": config::text(agent)?},
                "resume_vm": false,
            }),
        )?;
        // Restore the original blank devices first. A drive override alone
        // does not notify the guest that the backing store changed.
        for (id, path) in [("tools", disks.tools), ("own", disks.own)] {
            self.call(
                "PATCH",
                &format!("/drives/{id}"),
                json!({
                    "drive_id": id,
                    "path_on_host": config::text(path)?,
                }),
            )?;
        }
        self.call("PATCH", "/vm", json!({"state": "Resumed"}))?;
        // Leave no accessible API on the user VM.
        fs::remove_file(self.socket).map_err(|source| store::write_error(self.socket, source))
    }

    fn call(&self, method: &str, route: &str, body: Value) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            match UnixStream::connect(self.socket) {
                Ok(stream) => break stream,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) && Instant::now() < deadline =>
                {
                    if let Some(reason) = self.process.exited() {
                        return Err(Error::Framework(reason));
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(source) => return Err(store::read_error(self.socket, source)),
            }
        };
        request(stream, method, route, &body)
            .map_err(|source| store::read_error(self.socket, source))
    }
}

fn request(mut stream: UnixStream, method: &str, route: &str, body: &Value) -> io::Result<()> {
    let body = body.to_string();
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.set_read_timeout(Some(super::BOOT_TIMEOUT))?;
    write!(
        stream,
        "{method} {route} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )?;
    let mut reply = BufReader::new(stream).take(256);
    let mut line = String::new();
    reply.read_line(&mut line)?;
    if line.ends_with("\r\n") && line.starts_with("HTTP/1.1 204 ") {
        return Ok(());
    }
    let status = line
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok());
    Err(io::Error::other(format!(
        "Firecracker {method} {route} failed (HTTP {})",
        status.unwrap_or_default()
    )))
}
