//! The Ports section in Sheprd's demo: made-up servers its projects run,
//! with pids past any a system hands out, so no action reaches a process.

use super::Listener;
use crate::{listening_ports::Bind, processes::Identity};
use std::path::PathBuf;

/// The first made-up pid; each server takes the next.
const FIRST_PID: u32 = 1_999_990_001;

/// Each server: port, bind, process, name, command, project, CPU, and MiB.
type Server = (
    u16,
    Bind,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    f32,
    u64,
);

const SERVERS: [Server; 6] = [
    (
        3000,
        Bind::Loopback,
        "node",
        "next dev",           // i18n: data
        "node .bin/next dev", // i18n: data
        "acme-web",
        3.1,
        412,
    ),
    (
        8080,
        Bind::Any,
        "acme-api",
        "acme-api",
        "target/debug/acme-api --port 8080", // i18n: data
        "acme-api",
        0.6,
        96,
    ),
    (
        5173,
        Bind::Loopback,
        "node",
        "vitepress",
        "node .bin/vitepress dev docs", // i18n: data
        "docs-site",
        1.2,
        188,
    ),
    (
        5432,
        Bind::Loopback,
        "postgres",
        "postgres",
        "postgres -D /usr/local/var/postgres", // i18n: data
        "infra",
        0.2,
        64,
    ),
    (
        6379,
        Bind::Loopback,
        "redis-server",
        "redis",
        "redis-server 127.0.0.1:6379", // i18n: data
        "infra",
        0.1,
        12,
    ),
    (
        9229,
        Bind::Loopback,
        "node",
        "node --inspect",                // i18n: data
        "node --inspect jobs/worker.js", // i18n: data
        "acme-api",
        0.0,
        140,
    ),
];

/// The demo's listeners, as a scan would list them.
pub(super) fn listeners() -> Vec<Listener> {
    // Each started a few hours before the demo opened.
    // Fixed for the demo's life: a start time is part of a port's key, and
    // a key that moved each scan would close the port's details.
    static OPENED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let now = *OPENED.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    });
    let projects =
        crate::demo::current().map(|profile| profile.root().join("projects").join("demo-studio"));
    SERVERS
        .iter()
        .zip(FIRST_PID..)
        .map(
            |(&(number, bind, process, name, command, project, cpu, mib), pid)| Listener {
                identity: Identity {
                    pid,
                    started: now.saturating_sub(u64::from(number % 7 + 2) * 3_600),
                },
                number,
                bind,
                process: process.to_owned(),
                name: name.to_owned(),
                command: command.to_owned(),
                directory: projects.as_ref().map(|dir: &PathBuf| dir.join(project)),
                project: Some(project.to_owned()),
                cpu: Some(cpu),
                memory: mib << 20,
                system: false,
                desktop_app: false,
                paused: false,
            },
        )
        .collect()
}
