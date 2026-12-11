//! Command-line and SSH entry points for `sheprd-remote-control fleet …`.
//! Each talks to the running daemon over its control socket, falling back to
//! the locked files on disk when no daemon answers (for `apply`, `scrub`, and
//! `checkpoint`).

use super::{Error, Fleet, Result, lock, scrub};
use crate::control::fleet::sync;
use std::path::Path;

/// `fleet apply`, run over SSH: hands `apply` to the running daemon, or,
/// with none running, applies it to the log on disk, which the daemon
/// reads when it starts. Blocking.
pub fn run_apply(state_dir: &Path, apply: sync::Apply) -> Result<sync::Applied> {
    use crate::control::{Request, Response};
    let request = Request::Fleet(Box::new(sync::Ask::Apply(apply.clone())));
    let deadline = std::time::Instant::now() + lock::WAIT;
    loop {
        match crate::control::request(&crate::control::address(state_dir), &request) {
            Ok(Response::Fleet(answer)) => match *answer {
                sync::Answer::Applied(applied) => return Ok(applied),
                _ => return Err(Error::Daemon("an unexpected answer".to_owned())), // i18n: data
            },
            Ok(Response::Error { message, .. }) => return Err(Error::Daemon(message)),
            Ok(_) => return Err(Error::Daemon("an unexpected answer".to_owned())), // i18n: data
            Err(crate::control::Error::Connect(_)) => {}
            Err(error) => return Err(error.into()),
        }
        // No daemon answers. Held, the lock keeps a daemon from starting
        // and another update from writing until this one has; busy, a
        // daemon is starting, or another update is writing, and the
        // socket is tried again.
        if let Some(_lock) = lock::Lock::try_acquire(state_dir)? {
            let now = crate::web::now_ms();
            let fleet = Fleet::load(state_dir, now)?;
            return fleet.apply(&apply, now);
        }
        if std::time::Instant::now() >= deadline {
            return Err(Error::Busy);
        }
        lock::pause();
    }
}

/// `fleet bundle` or `fleet intro`, run over SSH: this computer's bundle
/// signed for a fleet, or its host intro, from the running daemon, which
/// holds the certificate authority's key. Blocking.
pub fn run_ask(state_dir: &Path, ask: sync::Ask) -> Result<sync::Answer> {
    use crate::control::{Request, Response};
    let request = Request::Fleet(Box::new(ask));
    match crate::control::request(&crate::control::address(state_dir), &request)? {
        Response::Fleet(answer) => Ok(*answer),
        Response::Error { message, .. } => Err(Error::Daemon(message)),
        _ => Err(Error::Daemon("an unexpected answer".to_owned())), // i18n: data
    }
}

/// `fleet admit`, run over SSH by the Sheprd of a computer in no fleet
/// that reaches this one and joins its fleet: the person reaches this
/// account, which proves they control it, as an invitation from here over
/// SSH does. Only a computer joins this way; a phone joins by pairing,
/// with a person's approval on a member. Blocking.
pub fn run_admit(state_dir: &Path, admission: sync::Admission) -> Result<sync::Answer> {
    let bundle = crate::control::fleet::Bundle::from_bytes(&sync::bytes(&admission.bundle)?)?;
    if bundle.kind != crate::control::fleet::Kind::Computer {
        return Err(Error::NotComputer);
    }
    let ask = sync::Ask::Admit {
        bundle: admission.bundle,
        signature: admission.signature,
        method: crate::control::fleet::Method::Ssh,
        level: admission.level,
    };
    run_ask(state_dir, ask)
}

/// `fleet checkpoint`, run by hand or over SSH: asks the running daemon to
/// checkpoint and prune its fleet log, or, with none running, acquires the
/// fleet lock and checkpoints the saved log on disk. Blocking.
pub fn run_checkpoint(state_dir: &Path) -> Result<bool> {
    use crate::control::{Request, Response};
    let request = Request::Fleet(Box::new(sync::Ask::Checkpoint));
    let deadline = std::time::Instant::now() + lock::WAIT;
    loop {
        match crate::control::request(&crate::control::address(state_dir), &request) {
            Ok(Response::Fleet(answer)) => match *answer {
                sync::Answer::Checkpoint { pruned } => return Ok(pruned),
                _ => return Err(Error::Daemon("an unexpected answer".to_owned())), // i18n: data
            },
            Ok(Response::Error { message, .. }) => return Err(Error::Daemon(message)),
            Ok(_) => return Err(Error::Daemon("an unexpected answer".to_owned())), // i18n: data
            Err(crate::control::Error::Connect(_)) => {}
            Err(error) => return Err(error.into()),
        }
        if let Some(_lock) = lock::Lock::try_acquire(state_dir)? {
            let now = crate::web::now_ms();
            let fleet = Fleet::load(state_dir, now)?;
            return fleet.checkpoint(now);
        }
        if std::time::Instant::now() >= deadline {
            return Err(Error::Busy);
        }
        lock::pause();
    }
}

/// `fleet scrub`, run over SSH or by hand: asks the running daemon to
/// forget its fleet, or, with none running, forgets it here and removes
/// the fleet's `authorized_keys` lines and relay records itself
/// ([`scrub`]). Succeeds only once they are gone. Blocking.
pub fn run_scrub(state_dir: &Path) -> Result<()> {
    let session = std::env::var("SSH_CONNECTION")
        .ok()
        .and_then(|connection| loopback_client_port(&connection));
    scrub_with(state_dir, session, scrub::offline)
}

/// The client port in `SSH_CONNECTION` ("client port server port") when
/// the client is on loopback, as a fleet member's session is: the daemon
/// spliced it to the SSH server from that port.
pub(crate) fn loopback_client_port(connection: &str) -> Option<u16> {
    let mut fields = connection.split_whitespace();
    let client: std::net::IpAddr = fields.next()?.parse().ok()?;
    let port = fields.next()?.parse().ok()?;
    client.is_loopback().then_some(port)
}

/// [`run_scrub`] for the fleet session `session`, with `offline`
/// forgetting the fleet when no daemon answers, run only while holding
/// the fleet folder's lock. Blocking.
pub(super) fn scrub_with(
    state_dir: &Path,
    session: Option<u16>,
    offline: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    use crate::control::{Request, Response};
    let request = Request::Fleet(Box::new(sync::Ask::Scrub { session }));
    let deadline = std::time::Instant::now() + lock::WAIT;
    loop {
        match crate::control::request(&crate::control::address(state_dir), &request) {
            Ok(Response::Fleet(answer)) if *answer == sync::Answer::Done => return Ok(()),
            Ok(Response::Error { message, .. }) => return Err(Error::Daemon(message)),
            Ok(_) => return Err(Error::Daemon("an unexpected answer".to_owned())), // i18n: data
            Err(crate::control::Error::Connect(_)) => {}
            Err(error) => return Err(error.into()),
        }
        // No daemon answers. Held, the lock keeps a daemon from loading
        // the fleet, and an offline update from writing it, until the
        // files are gone; busy, a daemon is starting (it loads the fleet
        // before it answers) or an update is writing, and the socket is
        // tried again.
        if let Some(_lock) = lock::Lock::try_acquire(state_dir)? {
            return offline(state_dir);
        }
        if std::time::Instant::now() >= deadline {
            return Err(Error::Busy);
        }
        lock::pause();
    }
}
