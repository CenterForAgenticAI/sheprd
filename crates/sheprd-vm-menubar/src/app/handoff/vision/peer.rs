//! Check the accepted end of this exact connection, not just a listener
//! which could disappear or share the port with another account.
use std::{
    io::Read,
    net::TcpStream,
    process::Stdio,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
const LSOF: &str = "/usr/sbin/lsof";
#[cfg(target_os = "linux")]
const LSOF: &str = "/usr/bin/lsof";

pub(super) fn owned_by_ollama(stream: &TcpStream) -> bool {
    let (Ok(server), Ok(client)) = (stream.peer_addr(), stream.local_addr()) else {
        return false;
    };
    if !server.ip().is_loopback() || !client.ip().is_loopback() || client == server {
        return false;
    }
    let uid = rustix::process::geteuid().as_raw();
    // -a intersects the OS user, command name, address and state selectors.
    // A process name alone is trivial for a different account to copy.
    let Ok(mut child) = sheprd_client::new_command(LSOF)
        .env_clear()
        .args(["-nP", "-a", "-u", &uid.to_string(), "-c", "/^ollama$/i"])
        .arg(format!("-i4TCP@{server}"))
        .args(["-sTCP:ESTABLISHED", "-F0n"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
    else {
        return false;
    };
    // A stuck tool or a full pipe must fail closed. Only read a small,
    // complete result once the child has exited.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return false,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
    let Some(stdout) = child.stdout.take() else {
        return false;
    };
    let mut fields = Vec::new();
    if stdout.take(16385).read_to_end(&mut fields).is_err() || fields.len() > 16384 {
        return false;
    }
    let expected = format!("n{server}->{client}");
    fields
        .split(|b| *b == 0)
        .any(|field| field.strip_prefix(b"\n").unwrap_or(field) == expected.as_bytes())
}
