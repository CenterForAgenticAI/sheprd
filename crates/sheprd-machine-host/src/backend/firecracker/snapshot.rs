//! A boot cache, never a checkpoint of a user's machine. Only the builder
//! gets to create a snapshot. Its only inputs are the pinned base, init and
//! device geometry. Real disks are attached to a different, paused VM.

mod api;
#[cfg(test)]
mod tests;

use super::{BOOT_TIMEOUT, FirecrackerProcess, config, vsock};
use crate::{Error, Result, Settings, backend::kvm::args::RuntimePaths, store};
use api::Api;
use sha2::{Digest as _, Sha256};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read as _, Write as _},
    os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _},
    path::Path,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const INIT: &[u8] = include_bytes!("../../../../../linux/sheprd-machine-agent/sandbox/init");
const READY: &str = "sheprd-template-ready-v1";
const RESTORE_PORT: u32 = 7472;
const POLL: Duration = Duration::from_millis(5);
const READ_ONLY: [&str; 3] = ["memory", "state", "init.tar"];

pub(super) fn enabled(settings: &Settings) -> bool {
    // Bound full snapshot size, including on hosts with very large guests.
    settings.memory_gib <= 4
        && std::env::var_os("SHEPRD_SANDBOX_SNAPSHOTS").is_some_and(|v| v == "1")
}

pub(super) fn start(
    program: &Path,
    disks: &config::Disks<'_>,
    settings: &Settings,
    runtime: &RuntimePaths,
) -> Result<FirecrackerProcess> {
    let base = program
        .parent()
        .ok_or_else(|| Error::NotInstalled(program.into()))?;
    let lock = lock_base(base).map_err(|source| store::read_error(base, source))?;
    let dir = base.join("boot-template");
    let blank = config::Disks {
        kernel: disks.kernel,
        base: disks.base,
        tools: &dir.join("init.tar"),
        own: &dir.join("blank.img"),
    };
    let config = config::template(&blank, settings, Path::new("builder.sock"))?;
    let lengths = [length(disks.tools)?, length(disks.own)?];
    let key = cache_key(program, &blank, &config, lengths)
        .map_err(|source| store::read_error(base, source))?;
    if !matches_cache(&dir, &key) {
        prepare(&dir, &blank, lengths, settings.memory_gib)
            .map_err(|source| store::write_error(&dir, source))?;
        capture(program, &config, &dir)?;
        publish(&dir, &key).map_err(|source| store::write_error(&dir, source))?;
    }

    let socket = runtime.dir.join("api.sock");
    if let Err(error) = fs::remove_file(&socket)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(store::write_error(&socket, error));
    }
    let process = FirecrackerProcess::with_api(program, None, &runtime.dir, &socket)?;
    let api = Api {
        socket: &socket,
        process: &process,
    };
    if let Err(error) = api.load(&dir, &runtime.agent_sock, disks) {
        // Rebuild next time. Never retry a possibly resumed VM on its disk.
        let _ = fs::remove_file(dir.join("ready"));
        return Err(error);
    }
    // The VMM now holds its own private mapping and has replaced both disks.
    drop(lock);
    initialize(&runtime.agent_sock, &process)?;
    Ok(process)
}

fn length(path: &Path) -> Result<u64> {
    fs::metadata(path)
        .map(|m| m.len())
        .map_err(|source| store::read_error(path, source))
}

fn lock_base(base: &Path) -> io::Result<File> {
    let lock = File::open(base)?;
    let deadline = Instant::now() + BOOT_TIMEOUT;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => thread::sleep(POLL),
            Err(error) => return Err(error.into()),
        }
    }
}

// The cache stays under the trusted, private base, never in a machine or
// clone. Match one host boot and the exact installed files, not just names.
fn cache_key(
    program: &Path,
    blank: &config::Disks<'_>,
    config: &[u8],
    lengths: [u64; 2],
) -> io::Result<Sha256> {
    let mut hash = Sha256::new();
    hash.update(fs::read("/proc/sys/kernel/random/boot_id")?);
    hash.update(INIT);
    hash.update(config);
    for len in lengths {
        hash.update(len.to_le_bytes());
    }
    for path in [program, blank.kernel, blank.base] {
        fingerprint(&mut hash, path, false)?;
    }
    Ok(hash)
}

fn fingerprint(hash: &mut Sha256, path: &Path, require_read_only: bool) -> io::Result<()> {
    let file = fs::symlink_metadata(path)?;
    if !file.is_file() {
        return Err(io::Error::other("expected regular template file"));
    }
    // An immediate replacement may reuse both the inode and change time.
    // Check the permissions set by publish independently of the signature.
    if require_read_only && !file.permissions().readonly() {
        return Err(io::Error::other("expected read-only template file"));
    }
    for value in [file.dev(), file.ino(), file.len()] {
        hash.update(value.to_le_bytes());
    }
    hash.update(file.ctime().to_le_bytes());
    hash.update(file.ctime_nsec().to_le_bytes());
    Ok(())
}

fn signature(dir: &Path, key: &Sha256) -> io::Result<[u8; 32]> {
    let mut hash = key.clone();
    for file in ["init.tar", "blank.img", "state", "memory"] {
        fingerprint(&mut hash, &dir.join(file), READ_ONLY.contains(&file))?;
    }
    Ok(hash.finalize().into())
}

fn matches_cache(dir: &Path, key: &Sha256) -> bool {
    if !fs::symlink_metadata(dir).is_ok_and(|m| {
        m.is_dir() && m.mode() & 0o077 == 0 && m.uid() == rustix::process::geteuid().as_raw()
    }) {
        return false;
    }
    let ready = dir.join("ready");
    fs::symlink_metadata(&ready).is_ok_and(|m| m.is_file() && m.len() == 32)
        && signature(dir, key).is_ok_and(|sig| fs::read(ready).is_ok_and(|bytes| bytes == sig))
}

fn prepare(
    dir: &Path,
    blank: &config::Disks<'_>,
    lengths: [u64; 2],
    memory: u16,
) -> io::Result<()> {
    // Always unlink old files, never truncate a memory file still mapped
    // by another sandbox. The directory lock serializes builders and loads.
    if dir.try_exists()? {
        fs::remove_dir_all(dir)?;
    }
    fs::DirBuilder::new().mode(0o700).create(dir)?;
    let volume = rustix::fs::statvfs(dir)?;
    if volume.f_bavail.saturating_mul(volume.f_frsize) < (u64::from(memory) + 1) << 30 {
        return Err(io::Error::new(
            io::ErrorKind::StorageFull,
            "not enough space for a Firecracker boot template",
        ));
    }
    placeholders(blank, lengths)
}

fn placeholders(blank: &config::Disks<'_>, lengths: [u64; 2]) -> io::Result<()> {
    let mut tar = tar::Builder::new(File::create_new(blank.tools)?);
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o755);
    header.set_size(INIT.len() as u64);
    tar.append_data(&mut header, "init", INIT)?;
    let tools = tar.into_inner()?;
    if tools.metadata()?.len() > lengths[0] {
        return Err(io::Error::other("sandbox tools disk too small"));
    }
    tools.set_len(lengths[0])?;
    File::create_new(blank.own)?.set_len(lengths[1])
}

fn publish(dir: &Path, key: &Sha256) -> io::Result<()> {
    for name in READ_ONLY {
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o400))?;
    }
    let sig = signature(dir, key)?;
    File::create_new(dir.join("ready"))?.write_all(&sig)
}

fn capture(program: &Path, config: &[u8], dir: &Path) -> Result<()> {
    let runtime = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|source| store::write_error(&std::env::temp_dir(), source))?;
    let path = runtime.path().join("vm.json");
    fs::write(&path, config).map_err(|source| store::write_error(&path, source))?;
    let socket = runtime.path().join("api.sock");
    let process = FirecrackerProcess::with_api(program, Some(&path), runtime.path(), &socket)?;
    let deadline = Instant::now() + BOOT_TIMEOUT;
    while !process.saw_line(READY) {
        if let Some(reason) = process.exited() {
            return Err(Error::Framework(reason));
        }
        if Instant::now() >= deadline {
            return Err(Error::Framework(
                "Firecracker boot template did not become ready".into(),
            ));
        }
        thread::sleep(POLL);
    }
    Api {
        socket: &socket,
        process: &process,
    }
    .capture(dir)
}

fn initialize(socket: &Path, process: &FirecrackerProcess) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        match vsock::connect_port(socket, RESTORE_PORT) {
            Ok(stream) => break stream,
            Err(source) if Instant::now() >= deadline => {
                return Err(store::read_error(socket, source));
            }
            Err(_) => {
                if let Some(reason) = process.exited() {
                    return Err(Error::Framework(reason));
                }
                thread::sleep(POLL);
            }
        }
    };
    let mut frame = [0u8; 40];
    getrandom::fill(&mut frame[8..])
        .map_err(|_| Error::Framework("cannot seed restored guest".into()))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|t| u64::try_from(t.as_nanos()).ok())
        .ok_or_else(|| Error::Framework("invalid host time".into()))?;
    frame[..8].copy_from_slice(&now.to_be_bytes());
    stream
        .write_all(&frame)
        .map_err(|source| store::write_error(socket, source))?;
    let mut answer = [0; 2];
    stream
        .read_exact(&mut answer)
        .map_err(|source| store::read_error(socket, source))?;
    if &answer != b"OK" {
        return Err(Error::Framework("guest refused restore".into()));
    }
    Ok(())
}
