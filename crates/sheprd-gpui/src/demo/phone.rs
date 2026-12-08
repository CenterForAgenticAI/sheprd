//! Showing the demo on a phone: the remote control daemon, run by the demo
//! app for its profile alone, and pairing the iOS or Android app, on a
//! simulator or a device, to it. The daemon reads the demo's made-up core
//! and chats and nothing else: its environment is the profile's, it sends
//! no push through the relay, and unless asked for the local network it
//! listens on this computer only. It starts only when a demo is started
//! with `--phone`; without it the demo starts no process at all.

use super::{Error, Profile};
use sheprd_remote_control::control::{self, PairingState, Request, Response};
use std::{
    path::PathBuf,
    process::Child,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Where the phone reaches the demo's daemon from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Simulators and emulators on this computer: loopback only.
    ThisComputer,
    /// Phones on the local network as well.
    Network,
}

/// What a pairing link is rewritten for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// An iOS simulator, which reaches this computer at `127.0.0.1`.
    Simulator,
    /// An Android emulator, which reaches it at `10.0.2.2`.
    Emulator,
    /// A phone on the local network, at the address the daemon offers.
    Device,
}

/// Said when a demo starts listening on the network, so nobody runs one on
/// shared Wi-Fi without knowing.
// i18n: data
pub(crate) const LAN_WARNING: &str = "Warning: this demo's phone daemon listens on every network interface until the demo closes. Anyone on this network can reach its pairing page; pairing still needs the printed link and your confirmation.";

/// The daemon the demo app runs, stopped when the app quits.
static DAEMON: Mutex<Option<Child>> = Mutex::new(None);

/// How long `pair` waits for the phone to claim the link.
pub(crate) const CLAIM_WAIT: Duration = Duration::from_secs(180);

impl Profile {
    /// The daemon's state folder: its keys, devices, and control socket.
    pub(crate) fn remote_dir(&self) -> PathBuf {
        self.root().join("remote")
    }

    /// How a phone reaches this demo, when it was started with `--phone`.
    pub(crate) fn phone(&self) -> Option<Reach> {
        match std::fs::read_to_string(self.root().join("phone"))
            .ok()?
            .trim()
        {
            "network" => Some(Reach::Network),
            _ => Some(Reach::ThisComputer),
        }
    }

    pub(super) fn set_phone(&self, reach: Reach) -> std::io::Result<()> {
        let word = match reach {
            Reach::ThisComputer => "this_computer",
            Reach::Network => "network",
        };
        std::fs::write(self.root().join("phone"), word)
    }

    pub(super) fn clear_phone(&self) -> std::io::Result<()> {
        for name in ["phone", "phone-port"] {
            match std::fs::remove_file(self.root().join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Asks the phone daemon of a demo that failed to start to stop, as its
    /// app's quit would have; nothing when it has none or it is gone.
    pub(crate) fn stop_phone(&self) {
        if self.phone().is_some() {
            let address = control::address(&self.remote_dir());
            let _ = control::request(&address, &Request::Shutdown);
        }
    }

    /// The HTTPS port the demo's daemon listens on, once it started.
    pub(crate) fn phone_port(&self) -> Option<u16> {
        std::fs::read_to_string(self.root().join("phone-port"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }
}

/// In the demo app: starts the remote control daemon for `profile`, when
/// it asks for one. Its output goes to `remote.log`.
pub(super) fn start(profile: &Profile) -> Result<(), Error> {
    let Some(reach) = profile.phone() else {
        return Ok(());
    };
    let binary = crate::bundled::locate("sheprd-remote-control").ok_or(Error::NoDaemon)?;
    let port = free_port()?;
    let root = profile.root();
    let chats = sheprd_chat_protocol::endpoint_dir().ok_or(Error::NoState)?;
    let mut command = sheprd_client::new_command(binary);
    command
        .arg("serve")
        .arg("--state-dir")
        .arg(profile.remote_dir())
        .args(["--port", &port.to_string()])
        .args([
            "--bind",
            match reach {
                Reach::ThisComputer => "127.0.0.1",
                Reach::Network => "all",
            },
        ])
        .arg("--herdr-socket")
        .arg(root.join("herdr-absent.sock"))
        .arg("--core-socket")
        .arg(profile.core_socket())
        // Demo mode seals this separate process too (no real Git, host
        // commands, SSH, or GitHub sign-ins), and `--exit-with-parent` ends
        // it with the demo app even when the app crashes or is killed.
        .args([
            "--core-session",
            "demo",
            "--demo",
            "--no-push-relay",
            "--exit-with-parent",
        ])
        // Phones show the demo's computer, never this one's host name.
        .args([
            "--name",
            profile
                .preset()
                .scenes()
                .first()
                .map_or("demo-studio", |scene| scene.host()),
        ])
        .arg("--chat-dir")
        .arg(chats);
    // Pairing goes through the printed link, so the demo is never
    // advertised on the network, even when it listens there.
    command.arg("--no-bonjour");
    // This process already runs in the profile's environment.
    let log = std::fs::File::create(root.join("remote.log"))?;
    command
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    let child = command.spawn()?;
    std::fs::write(root.join("phone-port"), port.to_string())?;
    *DAEMON.lock().unwrap_or_else(PoisonError::into_inner) = Some(child);
    Ok(())
}

/// Stops the daemon the demo app started, if any.
pub(crate) fn stop() {
    if let Some(mut child) = DAEMON.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// A port nothing listens on now, picked by the system.
fn free_port() -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

/// A pairing link for `target`, and the claim answered once a phone makes
/// it within `wait`. A daemon on loopback is reached only from this
/// computer, so its claim is approved as the pairing dialog would. One on
/// the network (`--lan`) could be claimed by anyone's phone, whatever
/// `target` the link was written for: `confirm` is shown the claim's name
/// and code and must say they match the phone. `link` is called with the
/// link as soon as it is known. Blocking.
pub(crate) fn pair(
    profile: &Profile,
    target: Target,
    wait: Duration,
    mut link: impl FnMut(&str),
    confirm: impl FnOnce(&str, &str) -> bool,
) -> Result<String, Error> {
    let port = profile.phone_port().ok_or(Error::NoPhone)?;
    let address = control::address(&profile.remote_dir());
    let offer = match control::request(&address, &Request::Pair).map_err(Error::Pair)? {
        Response::Offer(offer) => offer,
        _ => return Err(Error::NoPhone),
    };
    let url = match target {
        Target::Simulator => rehost(&offer.url, &format!("127.0.0.1:{port}")),
        Target::Emulator => rehost(&offer.url, &format!("10.0.2.2:{port}")),
        Target::Device => offer.url.clone(),
    };
    link(&url);
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        let state = control::request(
            &address,
            &Request::Pairing {
                id: offer.id.clone(),
            },
        )
        .map_err(Error::Pair)?;
        if let Response::Pairing(PairingState::Claimed {
            device_name, code, ..
        }) = state
        {
            // What the daemon listens on decides, not the link's host: a
            // daemon on the network takes any address's claim.
            let loopback = profile.phone() == Some(Reach::ThisComputer);
            let allow = loopback || confirm(&device_name, &code);
            let approve = Request::Approve {
                id: offer.id.clone(),
                allow,
                code,
                hosts: Vec::new(),
                declined: Vec::new(),
                share_github: false,
                fleet: None,
            };
            control::request(&address, &approve).map_err(Error::Pair)?;
            return if allow {
                Ok(device_name)
            } else {
                Err(Error::Declined)
            };
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(Error::NotClaimed)
}

/// `url` with its `host:port` replaced by `host`.
pub(super) fn rehost(url: &str, host: &str) -> String {
    let Some(rest) = url.strip_prefix("https://") else {
        return url.to_owned();
    };
    let path = rest.find('/').map_or("", |at| &rest[at..]);
    format!("https://{host}{path}")
}
