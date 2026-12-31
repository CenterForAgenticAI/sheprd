use super::*;
use crate::install::location::linux_location;

#[test]
fn replacement_retains_backup_and_rolls_back_on_spawn_failure() -> anyhow::Result<()> {
    for mode in [Mode::Linux, Mode::Mac] {
        for fail in [false, true] {
            let root = tempfile::tempdir()?;
            let destination = root.path().join("installed");
            let candidate = root.path().join("candidate");
            let backup = root.path().join("backup");
            fs::write(&destination, b"old")?;
            fs::write(&candidate, b"new")?;
            let result = replace(
                &destination,
                &destination,
                &candidate,
                &backup,
                mode,
                || {
                    if fail {
                        Err(io(std::io::Error::other("spawn failed")))
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(result.is_err(), fail);
            assert_eq!(fs::read(&destination)?, if fail { b"old" } else { b"new" });
            if !fail {
                assert_eq!(fs::read(backup)?, b"old");
            }
        }
    }
    Ok(())
}

#[test]
fn replacement_rename_failure_restores_old() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let destination = root.path().join("installed");
    fs::write(&destination, b"old")?;
    let mut launched = false;
    assert!(
        replace(
            &destination,
            &destination,
            &root.path().join("missing"),
            &root.path().join("backup"),
            Mode::Mac,
            || {
                launched = true;
                Ok(())
            }
        )
        .is_err()
    );
    assert!(!launched, "must not launch");
    assert_eq!(fs::read(destination)?, b"old");
    Ok(())
}

#[test]
fn linux_failed_rename_removes_our_link_and_remains_eligible_for_retry() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let home = root.path().canonicalize()?;
    let destination = home.join("installed");
    let backup = home.join("backup");
    fs::write(&destination, b"old")?;
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))?;
    let original = fs::metadata(&destination)?;
    for _ in 0..2 {
        let mut launched = false;
        assert!(
            replace(
                &destination,
                &destination,
                &home.join("missing"),
                &backup,
                Mode::Linux,
                || {
                    launched = true;
                    Ok(())
                }
            )
            .is_err()
        );
        assert!(!launched, "must not launch");
        let current = fs::metadata(&destination)?;
        assert_eq!(current.ino(), original.ino());
        assert_eq!(current.nlink(), 1);
        assert!(!backup.exists());
        linux_location(&destination, &home, original.uid(), false)?;
    }
    let candidate = home.join("candidate");
    fs::write(&candidate, b"new")?;
    replace(
        &destination,
        &destination,
        &candidate,
        &backup,
        Mode::Linux,
        || Ok(()),
    )?;
    assert_eq!(fs::read(destination)?, b"new");
    assert_eq!(fs::read(backup)?, b"old");
    Ok(())
}

#[test]
fn failed_linux_backup_cleanup_preserves_changed_paths() -> anyhow::Result<()> {
    for change in ["destination", "backup", "destination-link", "backup-link"] {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("installed");
        let backup = root.path().join("backup");
        fs::write(&destination, b"old")?;
        let original = fs::metadata(&destination)?;
        fs::hard_link(&destination, &backup)?;
        let changed = if change.starts_with("destination") {
            &destination
        } else {
            &backup
        };
        if change.ends_with("-link") {
            fs::remove_file(changed)?;
            let other = if changed == &destination {
                &backup
            } else {
                &destination
            };
            std::os::unix::fs::symlink(other, changed)?;
        } else {
            let different = root.path().join("different");
            fs::write(&different, b"changed")?;
            fs::rename(different, changed)?;
        }
        let saved = fs::symlink_metadata(&backup)?;
        assert!(remove_failed_linux_backup(&destination, &backup, &original).is_err());
        assert_eq!(fs::symlink_metadata(&backup)?.ino(), saved.ino());
    }
    Ok(())
}

#[test]
fn mac_replaces_entire_bundle_and_preserves_recovery() -> anyhow::Result<()> {
    for fail in [false, true] {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("Herdr.app");
        let candidate = root.path().join("candidate.app");
        let backup = root.path().join("previous.app");
        fs::create_dir(&destination)?;
        fs::create_dir(&candidate)?;
        fs::write(destination.join("old-only"), b"old")?;
        fs::write(candidate.join("new-only"), b"new")?;
        assert_eq!(
            replace(
                &destination,
                &destination,
                &candidate,
                &backup,
                Mode::Mac,
                || if fail {
                    Err(io(std::io::Error::other("launch failed")))
                } else {
                    Ok(())
                }
            )
            .is_err(),
            fail
        );
        assert_eq!(destination.join("old-only").exists(), fail);
        assert_eq!(destination.join("new-only").exists(), !fail);
        if !fail {
            assert!(backup.join("old-only").exists());
        }
    }
    Ok(())
}

#[test]
fn real_executable_archive_installs_relaunches_and_rolls_back() -> anyhow::Result<()> {
    use sha2::{Digest, Sha256};
    const ISOLATED: &str = "HERDR_TEST_UPDATER_REPLACEMENT_CHILD";
    if env::var_os(ISOLATED).is_none() {
        // Extraction opens the executable for writing. A concurrent test's fork
        // can inherit that descriptor until exec and make our relaunch fail with
        // ETXTBSY. Exercise the real extract/swap/exec path in its own process,
        // with no sibling test threads that can inherit the writable descriptor.
        assert!(
            Command::new(env::current_exe()?)
                .args([
                    "--exact",
                    "install::tests::replacement::real_executable_archive_installs_relaunches_and_rolls_back",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(ISOLATED, "1")
                .status()?
                .success()
        );
        return Ok(());
    }
    for fail in [false, true] {
        let root = tempfile::tempdir()?;
        let parent = root.path().canonicalize()?;
        let destination = parent.join("herdr-gpui");
        fs::copy("/bin/cat", &destination)?;
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o700))?;
        let old = fs::read(&destination)?;
        let uid = fs::metadata(&destination)?.uid();
        linux_location(&destination, &parent, uid, false)?;
        let installation = Installation {
            product: Product::Sheprd,
            mode: Mode::Linux,
            destination: destination.clone(),
            executable: destination.clone(),
            uid,
        };
        let stage = private_directory(&parent)?;
        let payload = parent.join("portable-executable");
        let source = parent.join("fixture.c");
        fs::write(
            &source,
            b"#include <stdio.h>\nint main(int argc, char **argv) {\n    if (argc != 2) return 1;\n    return puts(argv[1]) == EOF;\n}\n",
        )?;
        // Build an ordinary relocatable executable. Apple's system binaries
        // can retain platform restrictions even after ad-hoc re-signing.
        output(
            Command::new("/usr/bin/env")
                .arg("PATH=/usr/bin:/bin")
                .arg("/usr/bin/cc")
                .arg(&source)
                .arg("-o")
                .arg(&payload),
            &AtomicBool::new(false),
        )?;
        fs::set_permissions(&payload, fs::Permissions::from_mode(0o700))?;
        let expected_payload = fs::read(&payload)?;
        let archive_path = stage.path().join("archive.tar.gz");
        let encoder = GzEncoder::new(File::create(&archive_path)?, Compression::fast());
        let mut archive = tar::Builder::new(encoder);
        // Match release packaging, without append_file's platform-dependent
        // GNU sparse detection for linker-created executable files.
        let mut header = tar::Header::new_ustar();
        header.set_size(expected_payload.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        archive.append_data(
            &mut header,
            "herdr-gpui-20260920.2-portable-test",
            expected_payload.as_slice(),
        )?;
        archive.into_inner()?.finish()?;
        let bytes = fs::read(&archive_path)?;
        let asset = release::Asset {
            target: "portable-test".into(),
            name: "herdr-gpui-20260920.2-portable-test-update.tar.gz".into(),
            size: bytes.len() as u64,
            sha256: Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        };
        let offer = release::Offer {
            manifest: release::Manifest {
                schema: 1,
                version: "20260920.2".into(),
                assets: vec![asset.clone()],
            },
            asset,
            manifest_bytes: vec![],
            signature: vec![],
            notes: String::new(),
        };
        let cancel = AtomicBool::new(false);
        // No signing-key bypass in production: this fixture enters below
        // manifest authentication to exercise real hash/extract/swap/exec.
        let (_tree, candidate) = candidate(stage.path(), &installation, &offer, &cancel)?;
        let backup = stage.path().join("previous-installation");
        let result = replace(
            &destination,
            &destination,
            &candidate,
            &backup,
            Mode::Linux,
            || {
                let mut command = Command::new(&destination);
                command.arg("restarted successfully");
                if fail {
                    command.current_dir(parent.join("missing-directory"));
                }
                let text = output(&mut command, &cancel)?;
                assert_eq!(text, "restarted successfully\n");
                Ok(())
            },
        );
        let mut report = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(stage.path().join("install-result.txt"))?;
        record_result(&mut report, &result)?;
        assert_eq!(result.is_err(), fail, "{result:?}");
        assert_eq!(
            fs::read(&destination)?,
            if fail { old.clone() } else { expected_payload }
        );
        assert!(archive_path.exists());
        if !fail {
            assert_eq!(fs::read(backup)?, old);
        } else {
            assert!(
                fs::read_to_string(stage.path().join("install-result.txt"))?
                    .contains("restart failed")
            );
        }
    }
    Ok(())
}

struct MacLaunchTools {
    root: TempDir,
    bundle: PathBuf,
    open: PathBuf,
    lsappinfo: PathBuf,
    events: PathBuf,
    running: PathBuf,
    fail_count: PathBuf,
}

impl MacLaunchTools {
    fn new() -> anyhow::Result<Self> {
        let root = tempfile::tempdir()?;
        let bundle = root.path().join("Applications/Sheprd.app");
        fs::create_dir_all(&bundle)?;
        let bin = root.path().join("bin");
        fs::create_dir(&bin)?;
        let events = root.path().join("events");
        let running = root.path().join("running");
        let fail_count = root.path().join("fail-count");
        let open = bin.join("open");
        let lsappinfo = bin.join("lsappinfo");
        let open_script = format!(
            "#!/bin/sh\n\
             printf 'open:' >> '{events}'\n\
             for arg in \"$@\"; do printf ' [%s]' \"$arg\" >> '{events}'; done\n\
             printf '\\n' >> '{events}'\n\
             printf 'locale: LC_ALL=%s LANG=%s\\n' \"${{LC_ALL-unset}}\" \"${{LANG-unset}}\" >> '{events}'\n\
             if [ -e '{fail}' ]; then\n\
               remaining=$(cat '{fail}')\n\
               if [ \"$remaining\" -gt 0 ]; then\n\
                 printf '%s' \"$((remaining - 1))\" > '{fail}'\n\
                 exit 1\n\
               fi\n\
             fi\n\
             exit 0\n",
            events = events.display(),
            fail = fail_count.display(),
        );
        let lsappinfo_script = format!(
            "#!/bin/sh\n\
             printf 'lsappinfo: %s\\n' \"$*\" >> '{events}'\n\
             [ -e '{running}' ] && cat '{running}'\n\
             exit 0\n",
            events = events.display(),
            running = running.display(),
        );
        fs::write(&open, open_script)?;
        fs::set_permissions(&open, fs::Permissions::from_mode(0o755))?;
        fs::write(&lsappinfo, lsappinfo_script)?;
        fs::set_permissions(&lsappinfo, fs::Permissions::from_mode(0o755))?;
        Ok(Self {
            root,
            bundle,
            open,
            lsappinfo,
            events,
            running,
            fail_count,
        })
    }

    fn config(&self) -> apply::MacLaunch<'_> {
        apply::MacLaunch {
            product: Product::Sheprd,
            bundle_id: "so.pen.herdr-gpui.test",
            open: &self.open,
            lsappinfo: &self.lsappinfo,
            dock_release: Duration::ZERO,
            retry_delay: Duration::ZERO,
            lsappinfo_timeout: Duration::from_secs(5),
            open_timeout: Duration::from_secs(5),
        }
    }

    fn events(&self) -> Vec<String> {
        fs::read_to_string(&self.events)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn mac_relaunch_opens_bundle_via_launch_services_without_locale() -> anyhow::Result<()> {
    let tools = MacLaunchTools::new()?;
    let mut waited = false;
    apply::launch_mac_with(&tools.bundle, &[], Path::new("/"), &tools.config(), || {
        waited = true;
        true
    })?;
    assert!(waited);
    let events = tools.events();
    assert_eq!(
        events,
        vec![
            "lsappinfo: find bundleid=so.pen.herdr-gpui.test".to_owned(),
            format!("open: [--] [{}]", tools.bundle.display()),
            "locale: LC_ALL=unset LANG=unset".to_owned(),
        ]
    );
    Ok(())
}

#[test]
fn mac_relaunch_resolves_relative_socket_paths_and_forwards_args() -> anyhow::Result<()> {
    let tools = MacLaunchTools::new()?;
    fs::write(&tools.running, "ASN:0x0-0x1-\"Sheprd\":\n")?;
    let args = vec![
        OsString::from("--socket"),
        OsString::from("./herdr client.sock"),
        OsString::from("--classic"),
    ];
    apply::launch_mac_with(
        &tools.bundle,
        &args,
        Path::new("/Users/example/work"),
        &tools.config(),
        || false,
    )?;
    let events = tools.events();
    assert!(
        events.contains(&format!(
            "open: [-n] [-a] [{}] [--args] [--socket] [/Users/example/work/./herdr client.sock] [--classic]",
            tools.bundle.display()
        )),
        "unexpected open invocation: {events:?}"
    );

    let abs_tools = MacLaunchTools::new()?;
    let abs_args = vec![
        OsString::from("--socket"),
        OsString::from("/var/run/herdr.sock"),
    ];
    apply::launch_mac_with(
        &abs_tools.bundle,
        &abs_args,
        Path::new("/Users/example/work"),
        &abs_tools.config(),
        || true,
    )?;
    assert!(
        abs_tools.events().contains(&format!(
            "open: [-a] [{}] [--args] [--socket] [/var/run/herdr.sock]",
            abs_tools.bundle.display()
        )),
        "absolute --socket path should not be altered: {:?}",
        abs_tools.events()
    );
    Ok(())
}

#[test]
fn mac_relaunch_resolves_every_path_the_vm_app_takes() -> anyhow::Result<()> {
    let tools = MacLaunchTools::new()?;
    let config = apply::MacLaunch {
        product: Product::Vm,
        ..tools.config()
    };
    for (given, resolved) in [
        (
            ["--tokens", "tokens.json"],
            "[--tokens] [/work/tokens.json]",
        ),
        (
            ["--broker-bin", "bin/broker"],
            "[--broker-bin] [/work/bin/broker]",
        ),
        (["--broker-bin", "broker"], "[--broker-bin] [broker]"),
        (["--socket", "vm.sock"], "[--socket] [/work/vm.sock]"),
    ] {
        let args = given.map(OsString::from);
        apply::launch_mac_with(&tools.bundle, &args, Path::new("/work"), &config, || true)?;
        let events = tools.events();
        assert!(
            events.iter().any(|event| event.ends_with(resolved)),
            "{resolved}: {events:?}"
        );
    }
    Ok(())
}

#[test]
fn mac_relaunch_retries_transient_open_failures_and_rolls_back_when_exhausted() -> anyhow::Result<()>
{
    let tools = MacLaunchTools::new()?;
    fs::write(&tools.fail_count, "2")?;
    apply::launch_mac_with(&tools.bundle, &[], Path::new("/"), &tools.config(), || true)?;
    let open_calls = tools
        .events()
        .iter()
        .filter(|line| line.starts_with("open:"))
        .count();
    assert_eq!(open_calls, 3, "expected retry until third attempt succeeds");

    let destination = tools.root.path().join("Herdr.app");
    let candidate = tools.root.path().join("candidate.app");
    let backup = tools.root.path().join("previous.app");
    fs::create_dir(&destination)?;
    fs::create_dir(&candidate)?;
    fs::write(destination.join("version"), b"old")?;
    fs::write(candidate.join("version"), b"new")?;
    fs::write(&tools.fail_count, "5")?;
    let result = replace(
        &destination,
        &destination,
        &candidate,
        &backup,
        Mode::Mac,
        || apply::launch_mac_with(&destination, &[], Path::new("/"), &tools.config(), || true),
    );
    assert!(
        matches!(result, Err(Error::RelaunchFailed(_))),
        "expected RelaunchFailed, got {result:?}"
    );
    assert_eq!(fs::read(destination.join("version"))?, b"old");
    assert_eq!(fs::read(candidate.join("version"))?, b"new");
    assert!(!backup.exists());
    Ok(())
}

#[test]
fn mac_relaunch_bounds_hung_lsappinfo_and_open_children() -> anyhow::Result<()> {
    let tools = MacLaunchTools::new()?;
    let sleeper = tools.root.path().join("bin/hang");
    fs::write(&sleeper, "#!/bin/sh\nexec /bin/sleep 30\n")?;
    fs::set_permissions(&sleeper, fs::Permissions::from_mode(0o755))?;

    // A hung lsappinfo times out and falls back to plain open without wedging.
    let mut lsappinfo_hung = tools.config();
    lsappinfo_hung.lsappinfo = &sleeper;
    lsappinfo_hung.lsappinfo_timeout = Duration::from_millis(100);
    apply::launch_mac_with(&tools.bundle, &[], Path::new("/"), &lsappinfo_hung, || true)?;
    assert!(
        tools
            .events()
            .contains(&format!("open: [--] [{}]", tools.bundle.display())),
        "expected open to run after lsappinfo timeout: {:?}",
        tools.events()
    );

    // A hung open times out on every attempt and rolls back the replacement.
    let destination = tools.root.path().join("Herdr.app");
    let candidate = tools.root.path().join("candidate.app");
    let backup = tools.root.path().join("previous.app");
    fs::create_dir(&destination)?;
    fs::create_dir(&candidate)?;
    fs::write(destination.join("version"), b"old")?;
    fs::write(candidate.join("version"), b"new")?;
    let mut open_hung = tools.config();
    open_hung.open = &sleeper;
    open_hung.open_timeout = Duration::from_millis(100);
    let result = replace(
        &destination,
        &destination,
        &candidate,
        &backup,
        Mode::Mac,
        || apply::launch_mac_with(&destination, &[], Path::new("/"), &open_hung, || true),
    );
    assert!(
        matches!(result, Err(Error::Io(ref error)) if error.kind() == std::io::ErrorKind::TimedOut),
        "expected TimedOut, got {result:?}"
    );
    assert_eq!(fs::read(destination.join("version"))?, b"old");
    assert_eq!(fs::read(candidate.join("version"))?, b"new");
    assert!(!backup.exists());
    Ok(())
}
