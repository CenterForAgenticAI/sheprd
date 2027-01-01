//! Standalone Sheprd VM hosts. Only the address is saved. The SSH session
//! asks the broker first, then an already running desktop on the same host.

pub mod install;

use crate::auth::{open_lock_file, replace_private_file};
use serde::{Deserialize, Serialize};
use sheprd_machine_broker_client::{
    paths,
    protocol::{MachineInfo, validate_ssh_host},
};
use sheprd_machine_host::remote::inventory::MachineInfo as DesktopMachine;
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

const MAX_HOSTS: usize = 64;
const MAX_FILE: u64 = 32 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Broker(#[from] crate::Error),
    #[error(transparent)]
    Client(#[from] sheprd_machine_broker_client::Error),
    #[error("Cannot read or lock the VM host list: {0}")]
    Io(#[from] io::Error),
    #[error("Invalid VM installation reply or archive checksum")]
    Install,
    #[error("VM installation over SSH failed: {0}")]
    InstallSsh(#[source] sheprd_client::Error),
    #[error("Invalid VM host list: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Save up to {MAX_HOSTS} SSH hosts")]
    Limit,
    #[error("Invalid remote machine list: {0}")]
    Reply(#[source] serde_json::Error),
    #[error("Could not read remote VM status: {0}")]
    Ssh(#[from] sheprd_client::Error),
}

fn path() -> Result<PathBuf, Error> {
    Ok(paths::default_state_dir()?.join("machine-broker-hosts.json"))
}

pub fn saved() -> Result<Vec<String>, Error> {
    load(&path()?)
}

fn load(path: &Path) -> Result<Vec<String>, Error> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::Limit);
    }
    let mut hosts: Vec<String> = serde_json::from_slice(&bytes)?;
    if hosts.len() > MAX_HOSTS {
        return Err(Error::Limit);
    }
    for host in &hosts {
        validate_ssh_host(host)?;
    }
    hosts.sort();
    hosts.dedup();
    Ok(hosts)
}

#[derive(Clone, Copy)]
pub enum Change {
    Add,
    Remove,
}

pub fn update(change: Change, host: &str) -> Result<(), Error> {
    edit(&path()?, change, host)
}

fn edit(path: &Path, change: Change, host: &str) -> Result<(), Error> {
    validate_ssh_host(host)?;
    let lock = open_lock_file(path, &path.with_extension("lock"), true)?;
    lock.lock()?;
    let mut hosts = load(path)?;
    match (
        change,
        hosts.binary_search_by(|name| name.as_str().cmp(host)),
    ) {
        (Change::Add, Err(index)) => {
            if hosts.len() >= MAX_HOSTS {
                return Err(Error::Limit);
            }
            hosts.insert(index, host.to_owned());
        }
        (Change::Remove, Ok(index)) => {
            hosts.remove(index);
        }
        _ => return Ok(()),
    }
    replace_private_file(path, &serde_json::to_vec(&hosts)?)?;
    Ok(())
}

// Noninteractive SSH logins on macOS usually don't have the app in PATH.
const STATUS: &str = r#"
for broker in "$HOME/.local/opt/sheprd-vm/sheprd-machine-broker" \
              "/Applications/Sheprd VM.app/Contents/MacOS/sheprd-machine-broker" \
              "$HOME/Applications/Sheprd VM.app/Contents/MacOS/sheprd-machine-broker" \
              "/Applications/Sheprd.app/Contents/MacOS/sheprd-machine-broker" \
              "$HOME/Applications/Sheprd.app/Contents/MacOS/sheprd-machine-broker" \
              "$(command -v sheprd-machine-broker || true)" "$HOME/.local/bin/sheprd-machine-broker"; do
    if [ -f "$broker" ] && [ -x "$broker" ]; then
        "$broker" status --json && exit 0
        break
    fi
done
for app in /Applications/Sheprd.app/Contents/MacOS/sheprd \
           "$HOME/Applications/Sheprd.app/Contents/MacOS/sheprd" \
           "$(command -v sheprd || true)" "$HOME/.local/bin/sheprd"; do
    if [ -f "$app" ] && [ -x "$app" ]; then
        printf 'desktop\n'
        "$app" machine list --json
        case $? in
            0|4) exit 0 ;;
            *) break ;;
        esac
    fi
done
echo 'Open Sheprd VM on this host or start its broker.' >&2
exit 1
"#;

fn command(host: &str) -> Result<Command, Error> {
    ssh_command(host, STATUS)
}

fn ssh_command(host: &str, script: &str) -> Result<Command, Error> {
    validate_ssh_host(host)?;
    let mut ssh = sheprd_client::new_command("ssh");
    ssh.env("SSH_ASKPASS_REQUIRE", "never")
        .args([
            "-T",
            "-a",
            "-x",
            "-oBatchMode=yes",
            "-oStrictHostKeyChecking=yes",
            "-oUpdateHostKeys=no",
            "-oConnectTimeout=8",
            "-oClearAllForwardings=yes",
            "-oPermitLocalCommand=no",
            "-oRemoteCommand=none",
            "-oForkAfterAuthentication=no",
            "--",
            host,
        ])
        .arg(format!(
            "exec /bin/sh -c {}",
            sheprd_client::shell_quote(script)
        ));
    Ok(ssh)
}

#[derive(Debug, Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum Status {
    Broker { machines: Vec<MachineInfo> },
    Desktop { machines: Vec<DesktopMachine> },
}

// Explicit framing keeps an empty desktop list distinct from an empty
// broker list. Only the broker can report headless sandboxes.
fn parse(bytes: &[u8]) -> Result<Status, Error> {
    #[derive(Deserialize)]
    struct List<T> {
        machines: Vec<T>,
    }
    if let Some(json) = bytes.strip_prefix(b"desktop\n") {
        let List { machines } = serde_json::from_slice(json).map_err(Error::Reply)?;
        Ok(Status::Desktop { machines })
    } else {
        let List { machines } = serde_json::from_slice(bytes).map_err(Error::Reply)?;
        Ok(Status::Broker { machines })
    }
}

pub fn status(host: &str) -> Result<Status, Error> {
    let mut bytes = Vec::new();
    sheprd_client::run_script_command(
        command(host)?,
        io::empty(),
        &mut bytes,
        sheprd_client::ScriptLimits {
            output: 2 * 1024 * 1024,
            idle: Duration::from_secs(15),
        },
        &AtomicBool::new(false),
    )?;
    parse(&bytes)
}

#[cfg(test)]
mod tests {
    use crate::inventory::{Change, Error, Status, command, edit, load, parse};
    use std::fs;

    #[test]
    fn inventory_saved_hosts_survive_reopening_and_invalid_data_is_not_replaced()
    -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("hosts.json");
        assert!(load(&path)?.is_empty());
        for host in ["user@studio", "mini", "mini"] {
            edit(&path, Change::Add, host)?;
        }
        assert_eq!(load(&path)?, ["mini", "user@studio"]);
        edit(&path, Change::Remove, "mini")?;
        assert_eq!(load(&path)?, ["user@studio"]);
        fs::write(&path, br#"["-oProxyCommand=bad"]"#)?;
        assert!(matches!(
            edit(&path, Change::Add, "office"),
            Err(Error::Client(_))
        ));
        assert!(load(&path).is_err());
        Ok(())
    }

    #[test]
    fn inventory_ssh_uses_a_fixed_command_and_checks_host_keys() -> Result<(), Error> {
        for bad in ["", "-v", "mini;echo", "host other"] {
            assert!(command(bad).is_err());
        }
        let cmd = command("person@office")?;
        let args: Vec<_> = cmd.get_args().collect();
        assert!(args.iter().any(|arg| *arg == "-oStrictHostKeyChecking=yes"));
        assert!(args.iter().any(|arg| *arg == "-oBatchMode=yes"));
        let [.., separator, destination, script] = args.as_slice() else {
            panic!("missing destination and command")
        };
        assert_eq!(*separator, "--");
        assert_eq!(*destination, "person@office");
        assert!(!script.to_string_lossy().contains("person@office"));
        assert!(script.to_string_lossy().contains("Sheprd VM.app"));
        Ok(())
    }

    #[test]
    fn inventory_accepts_broker_json_including_sandboxes() -> Result<(), Error> {
        let Status::Broker { machines } = parse(
            br#"{"machines":[{"name":"build","guest_os":"linux","state":{"state":"running"},"sandbox":true,"saved":false,"ready":true,"disk_bytes":0,"watchers":0,"disposable":false}],"images":[],"capacity":{}}"#,
        )? else { panic!("expected broker inventory") };
        assert!(machines[0].sandbox);
        assert!(machines[0].state.is_live());
        Ok(())
    }

    #[test]
    fn inventory_desktop_fallback_includes_empty_hosts_but_rejects_errors() -> Result<(), Error> {
        let Status::Desktop { machines } = parse(
            br#"desktop
{"machines":[{"name":"build","state":"running","cpus":4,"memory_gib":8,"display":"fit","disk_bytes":0}]}"#,
        )? else { panic!("expected desktop inventory") };
        assert_eq!(machines[0].name, "build");
        assert!(
            matches!(parse(b"desktop\n{\"machines\":[]}"), Ok(Status::Desktop { machines }) if machines.is_empty())
        );
        assert!(matches!(
            parse(b"desktop\n{\"error\":{}}"),
            Err(Error::Reply(_))
        ));
        assert!(matches!(
            parse(b"{\"machines\":[]}"),
            Ok(Status::Broker { .. })
        ));
        Ok(())
    }
}
