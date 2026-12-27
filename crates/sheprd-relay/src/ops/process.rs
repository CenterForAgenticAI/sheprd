//! The process's own use of the machine, under the names every Prometheus
//! client library uses. Read from `/proc` at each scrape: a few small
//! files the kernel answers from memory. Elsewhere than Linux there is
//! nothing to read and no series.

use super::metrics::single;

/// Clock ticks a second in `/proc/self/stat`: the kernel's user-visible
/// rate, 100 on every architecture the relays are built for.
const TICKS: f64 = 100.0;

/// What `/proc` says of this process; each absent when it could not be
/// read, so a missing number is never shown as zero.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Process {
    pub cpu_seconds: Option<f64>,
    pub max_fds: Option<u64>,
    pub open_fds: Option<u64>,
    pub resident_bytes: Option<u64>,
    pub threads: Option<u64>,
}

impl Process {
    /// The numbers now.
    #[must_use]
    pub fn now() -> Self {
        if !cfg!(target_os = "linux") {
            return Self::default();
        }
        let read = |name: &str| std::fs::read_to_string(format!("/proc/self/{name}")).ok();
        let status = read("status").unwrap_or_default();
        Self {
            cpu_seconds: read("stat").as_deref().and_then(cpu_seconds),
            max_fds: read("limits").as_deref().and_then(max_fds),
            open_fds: open_fds(),
            resident_bytes: field(&status, "VmRSS:").map(|kilobytes| kilobytes * 1024),
            threads: field(&status, "Threads:"),
        }
    }

    /// The families whose numbers are known.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(value) = self.cpu_seconds {
            single(
                &mut out,
                "process_cpu_seconds_total",
                "counter",
                "CPU time used, user and system, in seconds.",
                value,
            );
        }
        for (name, help, value) in [
            (
                "process_max_fds",
                "The most file descriptors it may open.",
                self.max_fds,
            ),
            (
                "process_open_fds",
                "File descriptors open now.",
                self.open_fds,
            ),
            (
                "process_resident_memory_bytes",
                "Memory it holds in RAM, in bytes.",
                self.resident_bytes,
            ),
            ("process_threads", "Threads running now.", self.threads),
        ] {
            if let Some(value) = value {
                single(&mut out, name, "gauge", help, value);
            }
        }
        out
    }
}

/// The first number after `name` in `/proc/self/status`.
fn field(status: &str, name: &str) -> Option<u64> {
    let line = status.lines().find_map(|line| line.strip_prefix(name))?;
    line.split_whitespace().next()?.parse().ok()
}

/// User and system time from `/proc/self/stat`: its 14th and 15th fields,
/// counted after the process's name, which may hold spaces and brackets.
fn cpu_seconds(stat: &str) -> Option<f64> {
    let (_, rest) = stat.rsplit_once(')')?;
    let mut fields = rest.split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    Some((user + system) as f64 / TICKS)
}

/// The soft limit on open files; `None` when it is unlimited.
fn max_fds(limits: &str) -> Option<u64> {
    let line = limits
        .lines()
        .find_map(|line| line.strip_prefix("Max open files"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// How many descriptors are open. Linux 6.2 and later give the count as
/// the directory's size; before that the entries are counted.
fn open_fds() -> Option<u64> {
    let size = std::fs::metadata("/proc/self/fd").ok()?.len();
    if size > 0 {
        return Some(size);
    }
    let entries = std::fs::read_dir("/proc/self/fd").ok()?;
    // Reading the directory opened one of its own.
    u64::try_from(entries.count().saturating_sub(1)).ok()
}

#[cfg(test)]
mod tests;
