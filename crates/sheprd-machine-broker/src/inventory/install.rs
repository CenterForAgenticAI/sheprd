//! Install a verified VM release over the same SSH connection policy as status.

use crate::inventory::{Error, ssh_command};
use std::{
    io::{self, Read},
    sync::atomic::AtomicBool,
    time::Duration,
};

const SCRIPT: &str = include_str!("install.sh");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Started,
    Installed,
}

fn run(host: &str, target: &str, digest: &str, input: impl Read + Send) -> Result<Vec<u8>, Error> {
    let script = format!(
        "expected={}\ndigest={}\n{SCRIPT}",
        sheprd_client::shell_quote(target),
        sheprd_client::shell_quote(digest)
    );
    let mut bytes = Vec::new();
    sheprd_client::run_script_command(
        ssh_command(host, &script)?,
        input,
        &mut bytes,
        sheprd_client::ScriptLimits {
            output: 512,
            idle: Duration::from_secs(90),
        },
        &AtomicBool::new(false),
    )
    .map_err(Error::InstallSsh)?;
    Ok(bytes)
}

pub fn probe(host: &str) -> Result<&'static str, Error> {
    match run(host, "", "", io::empty())?.as_slice() {
        b"aarch64-apple-darwin\n" => Ok("aarch64-apple-darwin"),
        b"x86_64-unknown-linux-gnu\n" => Ok("x86_64-unknown-linux-gnu"),
        b"aarch64-unknown-linux-gnu\n" => Ok("aarch64-unknown-linux-gnu"),
        _ => Err(Error::Install),
    }
}

pub fn send(
    host: &str,
    target: &str,
    digest: &str,
    input: impl Read + Send,
) -> Result<Outcome, Error> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Install);
    }
    match run(host, target, digest, input)?.as_slice() {
        b"started\n" => Ok(Outcome::Started),
        b"installed\n" => Ok(Outcome::Installed),
        _ => Err(Error::Install),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::inventory::install::{SCRIPT, send};
    use std::{io, process::Stdio};

    #[test]
    fn remote_vm_install_rejects_invalid_digest_before_ssh() {
        assert!(send("mini", "aarch64-apple-darwin", "bad", io::empty()).is_err());
    }

    #[test]
    fn remote_vm_install_probes_without_writing_and_refuses_truncated_archive() -> io::Result<()> {
        let home = tempfile::tempdir()?;
        let run = |expected: &str| {
            sheprd_client::new_command("/bin/sh")
                .args(["-c", SCRIPT])
                .env("HOME", home.path())
                .env("expected", expected)
                .env("digest", "0".repeat(64))
                .stdin(Stdio::null())
                .output()
        };
        let probe = run("")?;
        assert!(home.path().read_dir()?.next().is_none());
        if !probe.status.success() {
            assert!(
                String::from_utf8_lossy(&probe.stderr).contains("requires an Apple silicon")
                    || String::from_utf8_lossy(&probe.stderr).contains("needs dpkg-deb")
                    || String::from_utf8_lossy(&probe.stderr).contains("Already installed")
            );
            return Ok(());
        }
        let target = String::from_utf8_lossy(&probe.stdout);
        assert!(!run("another-target")?.status.success());
        assert!(!run(target.trim())?.status.success());
        let parent = home.path().join(if target.contains("darwin") {
            "Applications"
        } else {
            ".local/opt"
        });
        assert!(parent.read_dir()?.next().is_none());

        let destination = parent.join(if target.contains("darwin") {
            "Sheprd VM.app"
        } else {
            "sheprd-vm"
        });
        let missing = home.path().join("missing");
        std::os::unix::fs::symlink(&missing, &destination)?;
        for expected in ["", target.trim()] {
            let result = run(expected)?;
            assert!(!result.status.success());
            assert!(String::from_utf8_lossy(&result.stderr).contains("Already installed"));
            assert_eq!(destination.read_link()?, missing);
        }
        Ok(())
    }
}
