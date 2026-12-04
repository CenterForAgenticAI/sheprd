#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

mod badge;
#[cfg(unix)]
mod batch;
#[cfg(unix)]
mod bench;
mod en_xa;
#[cfg(unix)]
mod naming;
#[cfg(target_os = "linux")]
mod pinned;
#[cfg(unix)]
mod process;
#[cfg(unix)]
mod retry;
#[cfg(unix)]
mod scan;
mod section;
mod sort;
mod state;

/// A scan the OS refused, as the worker reports it.
#[cfg(unix)]
pub(super) fn scan_failure() -> crate::Error {
    Error::Scan(std::io::Error::other("Operation not permitted")).into()
}

/// A listener of pid `pid` on `number`, started at `started`.
pub(super) fn listener(number: u16, pid: u32, started: u64) -> Listener {
    Listener {
        identity: Identity { pid, started },
        number,
        bind: Bind::Loopback,
        process: "node".into(),
        name: "vite".into(),
        command: "node /home/dev/app/node_modules/.bin/vite".into(),
        directory: Some(PathBuf::from("/home/dev/app")),
        project: Some("app".into()),
        cpu: None,
        memory: 0,
        system: false,
        desktop_app: false,
        paused: false,
    }
}
