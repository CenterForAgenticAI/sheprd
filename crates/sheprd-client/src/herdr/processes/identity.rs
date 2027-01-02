//! What tells one process apart from a later one given the same PID: its
//! birth, read on the host it runs on, with its parent and group.

/// A process's parent, process group, and birth. `started` is clock ticks
/// since boot on Linux and microseconds since the epoch on macOS; it is
/// only ever compared with another reading on the same host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub parent: u32,
    pub group: u32,
    pub started: u64,
}

/// Bytes of `/proc/PID/stat` read; the start time is its 22nd field.
#[cfg(target_os = "linux")]
const MAX_STAT: u64 = 8192;

/// `pid` on this host, as `/proc/PID/stat` gives it; `None` when it is gone
/// or cannot be read.
#[cfg(target_os = "linux")]
pub fn local_identity(pid: u32) -> Option<ProcessIdentity> {
    use std::io::Read;
    let mut stat = String::new();
    std::fs::File::open(format!("/proc/{pid}/stat"))
        .ok()?
        .take(MAX_STAT)
        .read_to_string(&mut stat)
        .ok()?;
    parse_stat(&stat)
}

/// The parent, group and start ticks in a `/proc/PID/stat` line. The
/// command name before them may hold spaces or `)`, so the fields are read
/// after its last `)`.
#[cfg(any(target_os = "linux", test))]
fn parse_stat(stat: &str) -> Option<ProcessIdentity> {
    let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some(ProcessIdentity {
        parent: fields.get(1)?.parse().ok()?,
        group: fields.get(2)?.parse().ok()?,
        started: fields.get(19)?.parse().ok()?,
    })
}

/// The process group in front of `pid`'s controlling terminal on this host,
/// the job that has the terminal now; `None` when it has no terminal, is
/// gone, or cannot be read. A shell with its own group in front is idle at
/// its prompt.
#[cfg(target_os = "linux")]
pub fn local_foreground_group(pid: u32) -> Option<u32> {
    use std::io::Read;
    let mut stat = String::new();
    std::fs::File::open(format!("/proc/{pid}/stat"))
        .ok()?
        .take(MAX_STAT)
        .read_to_string(&mut stat)
        .ok()?;
    parse_foreground_group(&stat)
}

/// The terminal's foreground group in a `/proc/PID/stat` line, its 8th
/// field: -1 without a terminal.
#[cfg(any(target_os = "linux", test))]
fn parse_foreground_group(stat: &str) -> Option<u32> {
    let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let group: i64 = fields.get(5)?.parse().ok()?;
    u32::try_from(group).ok().filter(|group| *group > 0)
}

/// [`local_foreground_group`] on this Mac, from the kernel's record.
#[cfg(target_os = "macos")]
pub fn local_foreground_group(pid: u32) -> Option<u32> {
    use libproc::libproc::{bsd_info::BSDInfo, proc_pid::pidinfo};
    let pid = i32::try_from(pid).ok().filter(|pid| *pid > 0)?;
    let info = pidinfo::<BSDInfo>(pid, 0).ok()?;
    Some(info.e_tpgid).filter(|group| *group > 0)
}

/// No other host's terminals are read here.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn local_foreground_group(_pid: u32) -> Option<u32> {
    None
}

/// `pid` on this Mac, from the kernel's record of it; `None` when it is
/// gone or cannot be read.
#[cfg(target_os = "macos")]
pub fn local_identity(pid: u32) -> Option<ProcessIdentity> {
    use libproc::libproc::{bsd_info::BSDInfo, proc_pid::pidinfo};
    let pid = i32::try_from(pid).ok().filter(|pid| *pid > 0)?;
    let info = pidinfo::<BSDInfo>(pid, 0).ok()?;
    Some(ProcessIdentity {
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        started: info
            .pbi_start_tvsec
            .saturating_mul(1_000_000)
            .saturating_add(info.pbi_start_tvusec),
    })
}

/// No other host's process metadata is read here.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn local_identity(_pid: u32) -> Option<ProcessIdentity> {
    None
}

/// Every process on this host that can be read, with its PID.
pub fn local_processes() -> Vec<(u32, ProcessIdentity)> {
    #[cfg(target_os = "linux")]
    let pids = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok());
    #[cfg(target_os = "macos")]
    let pids = libproc::processes::pids_by_type(libproc::processes::ProcFilter::All)
        .unwrap_or_default()
        .into_iter();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let pids = std::iter::empty();
    pids.filter_map(|pid: u32| Some((pid, local_identity(pid)?)))
        .collect()
}

/// Whether `root` started `pid`, or started what did. `None` when `pid` is
/// gone or cannot be read.
pub fn descends_from(pid: u32, root: u32) -> Option<bool> {
    descends(pid, root, |pid| Some(local_identity(pid)?.parent))
}

/// Ancestors looked through at most.
const MAX_ANCESTORS: usize = 1024;

fn descends(pid: u32, root: u32, parent: impl Fn(u32) -> Option<u32>) -> Option<bool> {
    let (mut child, mut above) = (pid, parent(pid)?);
    for _ in 0..MAX_ANCESTORS {
        if above == root {
            return Some(true);
        }
        if above <= 1 {
            return Some(false);
        }
        match parent(above) {
            Some(next) => (child, above) = (above, next),
            // It ended meanwhile, and `child` has another parent, or it is
            // one this user may not read, which `root` did not start.
            None => match parent(child) {
                Some(now) if now != above => above = now,
                _ => return Some(false),
            },
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests;
