//! The helper process that applies a committed update: it revalidates the
//! stage, waits on the parent's commit barrier, swaps the installation, and
//! records the outcome for manual recovery.
use super::{
    COMMIT_WAIT, HELPER, Mode, authenticate, candidate, io,
    location::{detect, lock_file, no_links, owned},
    read_request, stages,
};
use crate::{
    Product,
    error::{Error, Result},
};
use std::{
    cell::Cell,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        process::parent_id,
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode, ExitStatus, Stdio},
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

/// How long the macOS helper waits for the quitting app to finish exiting
/// before asking LaunchServices to open the replacement bundle.
const MAC_PARENT_EXIT_WAIT: Duration = Duration::from_secs(5);
const MAC_PARENT_POLL: Duration = Duration::from_millis(50);
/// Brief pause after the old app exits so Dock releases its pinned tile.
const MAC_DOCK_RELEASE: Duration = Duration::from_millis(200);
/// LaunchServices can briefly refuse a bundle that was just replaced.
const MAC_OPEN_ATTEMPTS: usize = 3;
const MAC_OPEN_RETRY_DELAY: Duration = Duration::from_secs(1);
/// Per-child deadlines so a hung LaunchServices call cannot wedge the helper
/// while holding the update locks.
const MAC_LSAPPINFO_TIMEOUT: Duration = Duration::from_secs(5);
const MAC_OPEN_TIMEOUT: Duration = Duration::from_secs(15);
const MAC_CHILD_POLL: Duration = Duration::from_millis(20);
const MAC_LSAPPINFO_OUTPUT_LIMIT: u64 = 4096;
const MAC_OPEN: &str = "/usr/bin/open";
const MAC_LSAPPINFO: &str = "/usr/bin/lsappinfo";
const MAC_PATH: &str = "/usr/bin:/bin";

pub(super) fn record_result(file: &mut File, result: &Result<()>) -> Result<()> {
    let text = match result {
        Ok(()) => "Update installed and restart process spawned. Startup health is not confirmed.\nKeep previous-installation until the new app is verified working.\n".to_owned(),
        Err(error) => {
            // Bound and escape even filenames/error text; no terminal controls
            // or shell commands from an error are copied into recovery guidance.
            let error: String = error.to_string().chars().flat_map(char::escape_default).take(4096).collect();
            format!("Update installation or restart failed.\nError: {error}\n\nRecovery:\nKeep this private staging directory, archive.tar.gz, and previous-installation (if present).\nClose all Sheprd instances; leave the daemon running.\nIf the original installation exists, try launching it manually; rollback may already have restored it.\nIf it is missing, restore previous-installation to the original installation location. Preserve any existing destination before replacing it; do not merge app bundles.\nIf there is no usable backup, manually install a verified signed release.\nNo automatic retry or cleanup will run.\n")
        }
    };
    file.rewind().map_err(io)?;
    file.write_all(text.as_bytes()).map_err(io)?;
    file.set_len(text.len() as u64).map_err(io)?;
    file.sync_all().map_err(io)
}

/// Where this update lands. A standalone `Herdr.app` given a `Sheprd.app` payload
/// moves to that name. Homebrew's receipt names the old path, so a bundle it
/// records stays put until its cask moves it, and an existing `Sheprd.app` is
/// never touched. `recorded` is asked only when a move is otherwise possible.
pub(super) fn target(
    destination: &Path,
    candidate: &Path,
    mode: Mode,
    recorded: impl FnOnce(&Path) -> bool,
) -> Result<PathBuf> {
    let renamed = super::bundle::renamed(destination)
        .filter(|renamed| mode == Mode::Mac && renamed.file_name() == candidate.file_name());
    let Some(renamed) = renamed else {
        return Ok(destination.to_owned());
    };
    if recorded(destination) {
        return Ok(destination.to_owned());
    }
    match fs::symlink_metadata(&renamed) {
        Ok(_) => Ok(destination.to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(renamed),
        Err(error) => Err(io(error)),
    }
}

/// Undo the legacy link, and only that: whatever else now sits at the path is
/// not ours to remove, so recovery stops there and both bundles survive.
fn remove_legacy_link(legacy: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(legacy) {
        Ok(meta) if meta.file_type().is_symlink() => fs::remove_file(legacy),
        Ok(_) => Err(std::io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// `target` is `destination`, or the new name [`target`] chose for it.
pub(super) fn replace(
    destination: &Path,
    target: &Path,
    candidate: &Path,
    backup: &Path,
    mode: Mode,
    launch: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let moved = target != destination;
    if backup.try_exists().map_err(io)? {
        return Err(Error::RecoveryExists);
    }
    let original = fs::symlink_metadata(destination).map_err(io)?;
    match mode {
        Mode::Linux => fs::hard_link(destination, backup).map_err(io)?,
        Mode::Mac => fs::rename(destination, backup).map_err(io)?,
    }
    if let Err(error) = fs::rename(candidate, target) {
        if mode == Mode::Mac {
            if let Err(rollback) = fs::rename(backup, destination) {
                return Err(Error::ReplacementRollback {
                    source: error,
                    rollback,
                    backup: backup.to_owned(),
                });
            }
        } else if let Err(cleanup) = remove_failed_linux_backup(destination, backup, &original) {
            return Err(Error::ReplacementCleanup {
                source: error,
                cleanup: Box::new(cleanup),
                backup: backup.to_owned(),
            });
        }
        return Err(io(error));
    }
    let linked = if moved {
        super::bundle::link_legacy(destination)
    } else {
        Ok(())
    };
    if let Err(error) = linked.and_then(|()| launch()) {
        // Move aside only the exact candidate we just installed; never delete
        // an arbitrary installation tree. Both copies survive failed recovery.
        let unlinked = if moved {
            remove_legacy_link(destination)
        } else {
            Ok(())
        };
        if let Err(recovery) = unlinked
            .and_then(|()| fs::rename(target, candidate))
            .and_then(|()| fs::rename(backup, destination))
        {
            return Err(Error::RestartRecovery {
                source: Box::new(error),
                recovery,
                backup: backup.to_owned(),
            });
        }
        return Err(error);
    }
    File::open(
        destination
            .parent()
            .ok_or(Error::MissingDestinationParent)?,
    )
    .map_err(io)?
    .sync_all()
    .map_err(io)
}

pub(super) fn remove_failed_linux_backup(
    destination: &Path,
    backup: &Path,
    original: &fs::Metadata,
) -> Result<()> {
    let current = fs::symlink_metadata(destination).map_err(io)?;
    let saved = fs::symlink_metadata(backup).map_err(io)?;
    // Remove only our extra hardlink, never a changed destination, symlink,
    // or recovery file whose identity no longer matches the original inode.
    if !original.is_file()
        || [&current, &saved].iter().any(|meta| {
            !meta.is_file() || meta.dev() != original.dev() || meta.ino() != original.ino()
        })
    {
        return Err(Error::RecoveryChanged);
    }
    fs::remove_file(backup).map_err(io)
}

/// Pass arguments excluding argv[0], before initializing GPUI. Recognized but
/// malformed helper invocations fail closed rather than starting the GUI.
pub(crate) fn run_helper(product: Product, args: &[OsString]) -> Option<ExitCode> {
    if args.first().is_none_or(|arg| arg != HELPER) {
        return None;
    }
    Some(
        if args.len() == 2 && helper(product, Path::new(&args[1])).is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        },
    )
}

fn helper(product: Product, stage: &Path) -> Result<()> {
    // Capture the quitting app's PID before signaling READY, while it is still
    // waiting on this helper. Once it exits, macOS reparents us to PID 1.
    let parent = parent_id();
    let cancel = AtomicBool::new(false);
    let installation = detect(product, &cancel)?;
    no_links(stage)?;
    if stage.parent() != installation.destination.parent()
        || !stage.file_name().is_some_and(|name| {
            name.as_encoded_bytes()
                .starts_with(stages::PREFIX.as_bytes())
        })
    {
        return Err(Error::StageLocation);
    }
    if owned(stage, installation.uid, true)?.mode() & 0o077 != 0 {
        return Err(Error::StagePermissions);
    }
    let request = read_request(stage, installation.uid)?;
    let offer = authenticate(product, &request)?;
    let _handoff = lock_file(&installation, ".update-handoff")?;
    candidate(stage, &installation, &offer, &cancel)?;
    // Create once only after stage/request validation. Holding the descriptor
    // avoids following a replaced result path after the GUI has gone away.
    let mut report = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(stage.join(stages::RESULT))
        .map_err(io)?;
    report
        .write_all(b"Helper armed; no committed installation outcome recorded yet.\n")
        .map_err(io)?;
    report.sync_all().map_err(io)?;
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = std::io::stdin()
            .take(40)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = sender.send(result);
    });
    std::io::stdout().write_all(b"READY\n").map_err(io)?;
    std::io::stdout().flush().map_err(io)?;
    let instruction = receiver
        .recv_timeout(COMMIT_WAIT)
        .map_err(Error::CommitBarrier)?
        .map_err(io)?;
    let mut expected = b"COMMIT\n".to_vec();
    expected.extend_from_slice(&request.token);
    if instruction != expected {
        return Err(Error::NotCommitted);
    }
    let args: Vec<OsString> = request.args.into_iter().map(OsString::from_vec).collect();
    let cwd = PathBuf::from(OsString::from_vec(request.cwd));
    let launching = Cell::new(false);
    let result = (|| {
        let start = Instant::now();
        let _lease = loop {
            match lock_file(&installation, ".update-lock") {
                Ok(lease) => break lease,
                Err(Error::LockContended) if start.elapsed() < Duration::from_secs(5) => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(error) => return Err(error),
            }
        };
        let fresh = detect(product, &cancel)?;
        if fresh.destination != installation.destination {
            return Err(Error::InstallationChanged);
        }
        // Never install the previously inspected tree. Rebuild from the authenticated
        // archive after the parent closes the barrier, then validate again.
        let (tree, candidate) = candidate(stage, &installation, &offer, &cancel)?;
        let backup = stage.join(stages::BACKUP);
        let target = target(
            &installation.destination,
            &candidate,
            installation.mode,
            crate::brew::recorded,
        )?;
        let executable = replacement_executable(&target, &candidate, (product, installation.mode))?;
        let result = replace(
            &installation.destination,
            &target,
            &candidate,
            &backup,
            installation.mode,
            || {
                launching.set(true);
                match installation.mode {
                    Mode::Linux => launch_linux(&executable, &args, &cwd),
                    Mode::Mac => launch_mac(product, &target, &args, &cwd, parent),
                }
            },
        );
        // Retain failed candidate as well as old installation for manual recovery.
        let _ = tree.keep();
        result
    })();
    let recorded = record_result(&mut report, &result);
    // Sheprd VM has quit by now, and it says at its next start that the update
    // failed. Once the new one was started there may be one running already.
    if result.is_err() && product == Product::Vm && !launching.get() {
        let _ = launch_mac(product, &installation.destination, &args, &cwd, parent);
    }
    match (result, recorded) {
        (Err(error), Err(record)) => Err(Error::RecordOutcome {
            source: Box::new(error),
            record: Box::new(record),
        }),
        (Err(error), _) => Err(error),
        (Ok(()), recorded) => recorded,
    }
}

/// Select from the validated candidate before moving it: the executable inside
/// the bundle can change during rebrand, whichever directory it lands in.
pub(super) fn replacement_executable(
    destination: &Path,
    candidate: &Path,
    (product, mode): (Product, Mode),
) -> Result<PathBuf> {
    match mode {
        Mode::Linux => Ok(destination.to_owned()),
        Mode::Mac => {
            let executable = super::bundle::executable(product, candidate)?;
            let name = executable.file_name().ok_or(Error::BundleNotExecutable)?;
            Ok(destination.join("Contents/MacOS").join(name))
        }
    }
}

fn launch_linux(executable: &Path, args: &[OsString], cwd: &Path) -> Result<()> {
    sheprd_client::new_command(executable)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(io)?;
    Ok(())
}

pub(super) struct MacLaunch<'a> {
    pub(super) product: Product,
    pub(super) bundle_id: &'a str,
    pub(super) open: &'a Path,
    pub(super) lsappinfo: &'a Path,
    pub(super) dock_release: Duration,
    pub(super) retry_delay: Duration,
    pub(super) lsappinfo_timeout: Duration,
    pub(super) open_timeout: Duration,
}

/// Launch the replaced macOS `.app` bundle through LaunchServices (`open`).
///
/// Spawning `Contents/MacOS/sheprd` directly from this helper leaves the new
/// app outside LaunchServices (`launchedByLS=0`, tracked as an anonymous
/// process rather than the registered bundle), which breaks macOS Local Network
/// privacy after an update even when the app remains enabled in System
/// Settings. Waiting for the old instance to exit first lets a plain `open`
/// reuse the pinned Dock tile unless another copy still holds the bundle ID.
fn launch_mac(
    product: Product,
    bundle: &Path,
    args: &[OsString],
    cwd: &Path,
    parent: u32,
) -> Result<()> {
    let config = MacLaunch {
        product,
        bundle_id: product.bundle_id(),
        open: Path::new(MAC_OPEN),
        lsappinfo: Path::new(MAC_LSAPPINFO),
        dock_release: MAC_DOCK_RELEASE,
        retry_delay: MAC_OPEN_RETRY_DELAY,
        lsappinfo_timeout: MAC_LSAPPINFO_TIMEOUT,
        open_timeout: MAC_OPEN_TIMEOUT,
    };
    launch_mac_with(bundle, args, cwd, &config, || {
        wait_for_parent_exit(parent, MAC_PARENT_EXIT_WAIT, MAC_PARENT_POLL)
    })
}

pub(super) fn launch_mac_with(
    bundle: &Path,
    args: &[OsString],
    cwd: &Path,
    config: &MacLaunch<'_>,
    wait_parent: impl FnOnce() -> bool,
) -> Result<()> {
    if wait_parent() && !config.dock_release.is_zero() {
        thread::sleep(config.dock_release);
    }
    let resolved_args = resolve_mac_args(config.product, args, cwd);
    let another_running =
        another_instance_running(config.lsappinfo, config.bundle_id, config.lsappinfo_timeout);
    let mut attempt = 1usize;
    loop {
        let mut command = sheprd_client::new_command(config.open);
        if another_running {
            command.arg("-n");
        }
        if resolved_args.is_empty() {
            command.arg("--").arg(bundle);
        } else {
            command
                .arg("-a")
                .arg(bundle)
                .arg("--args")
                .args(&resolved_args);
        }
        // LaunchServices passes `open`'s environment to the launched app and on
        // to the server and its terminals, so clear it rather than leaking a
        // locale such as `LC_ALL=C`.
        command
            .env_clear()
            .env("PATH", MAC_PATH)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let error = match wait_status_bounded(&mut command, config.open_timeout) {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => Error::RelaunchFailed(status),
            Err(error) => error,
        };
        if attempt >= MAC_OPEN_ATTEMPTS {
            return Err(error);
        }
        attempt += 1;
        if !config.retry_delay.is_zero() {
            thread::sleep(config.retry_delay);
        }
    }
}

/// Resolve relative path arguments against the saved working directory before
/// handing them to LaunchServices (`open`), which starts GUI apps with `cwd = /`.
pub(super) fn resolve_mac_args(product: Product, args: &[OsString], cwd: &Path) -> Vec<OsString> {
    let mut resolved = Vec::with_capacity(args.len());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        resolved.push(arg.clone());
        if product.takes_path(arg)
            && let Some(value) = iter.next()
        {
            let path = Path::new(value);
            if !value.is_empty()
                && !value.as_encoded_bytes().starts_with(b"-")
                && !path.is_absolute()
                // A bare program name is looked up in `PATH`, not in a folder.
                && !(arg == "--broker-bin" && path.components().count() == 1)
                && !cwd.as_os_str().is_empty()
            {
                resolved.push(cwd.join(path).into_os_string());
            } else {
                resolved.push(value.clone());
            }
        }
    }
    resolved
}

fn wait_for_parent_exit(parent: u32, limit: Duration, poll: Duration) -> bool {
    if parent <= 1 || parent_id() != parent {
        return true;
    }
    let start = Instant::now();
    while start.elapsed() < limit {
        thread::sleep(poll);
        if parent_id() != parent {
            return true;
        }
    }
    parent_id() != parent
}

fn wait_status_bounded(command: &mut Command, timeout: Duration) -> Result<ExitStatus> {
    let mut child = command.spawn().map_err(io)?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "macOS relaunch timed out",
                )));
            }
            Ok(None) => thread::sleep(MAC_CHILD_POLL.min(timeout.saturating_sub(start.elapsed()))),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io(error));
            }
        }
    }
}

fn another_instance_running(lsappinfo: &Path, bundle_id: &str, timeout: Duration) -> bool {
    let mut command = sheprd_client::new_command(lsappinfo);
    command
        .arg("find")
        .arg(format!("bundleid={bundle_id}"))
        .env_clear()
        .env("PATH", MAC_PATH)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout
            .take(MAC_LSAPPINFO_OUTPUT_LIMIT)
            .read_to_end(&mut bytes);
        let _ = tx.send(bytes);
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(MAC_CHILD_POLL.min(timeout.saturating_sub(start.elapsed()))),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let Some(status) = status.filter(ExitStatus::success) else {
        return false;
    };
    let _ = status;
    let remaining = timeout
        .saturating_sub(start.elapsed())
        .max(Duration::from_millis(50));
    rx.recv_timeout(remaining)
        .ok()
        .is_some_and(|bytes| !String::from_utf8_lossy(&bytes).trim().is_empty())
}
