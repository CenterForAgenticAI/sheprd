//! `sheprd-machine-broker sandbox`: a person making and using Firecracker
//! sandboxes from a shell, through the running broker.

use super::{Options, parse_options, resolve_socket};
use sheprd_machine_broker_client::{
    Client,
    protocol::{
        ClaimTarget, InstallInfo, InstallPhase, LeasePolicy, MAX_EXEC_TIMEOUT_MS, Owner, OwnerKind,
        Reply, Request, SANDBOX_IMAGE,
    },
};
use std::{
    io::{Write as _, stderr, stdout},
    process::ExitCode,
    time::Duration,
};

const POLL: Duration = Duration::from_millis(100);
/// What a shell says of a command that a signal or a time limit ended.
const NO_STATUS: u8 = 124;

pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some((action, rest)) = args.split_first() else {
        return Err("sandbox requires a subcommand: new, run, stop, or delete".into());
    };
    // Everything after the name, or after `--`, is the guest's command, so
    // its options are not read as this program's.
    let (own, command) = match action.as_str() {
        "run" => split_command(rest),
        _ => (rest, &[][..]),
    };
    let opts = parse_options(own)?;
    let mut client = connect(&opts)?;
    match action.as_str() {
        "new" => new(&mut client, &opts),
        "run" => exec(&mut client, only_name(&opts)?, command),
        "stop" => stop(&mut client, only_name(&opts)?),
        "delete" => delete(&mut client, only_name(&opts)?),
        other => Err(format!("unknown sandbox subcommand: {other}")),
    }
}

fn split_command(args: &[String]) -> (&[String], &[String]) {
    match args.iter().position(|arg| arg == "--") {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[]),
    }
}

fn connect(opts: &Options) -> Result<Client, String> {
    let socket = resolve_socket(opts)?;
    Client::connect(&socket).map_err(|error| {
        format!("{error}; start the broker with `sheprd-machine-broker service install`")
    })
}

fn only_name(opts: &Options) -> Result<&str, String> {
    match opts.positional.as_slice() {
        [name] => Ok(name),
        _ => Err("name one sandbox".into()),
    }
}

fn person() -> Result<Owner, String> {
    Owner::new("broker-cli-human", "Human CLI", OwnerKind::Human).map_err(|error| error.to_string())
}

/// Makes a sandbox, saying how far it is while the first one downloads.
fn new(client: &mut Client, opts: &Options) -> Result<ExitCode, String> {
    if !cfg!(target_os = "linux") {
        return Err("sandboxes need a Linux computer with KVM".into());
    }
    let name = match opts.positional.as_slice() {
        [] => None,
        [name] => Some(name.clone()),
        _ => return Err("name one sandbox".into()),
    };
    let started = client
        .create_linux(person()?, name, Some(SANDBOX_IMAGE.to_owned()))
        .map_err(|error| error.to_string())?;
    let mut said = String::new();
    while let Some(install) = install_of(client, &started.machine)? {
        if let InstallPhase::Failed { message } = install.phase {
            return Err(message);
        }
        let now = progress(&install.phase);
        if now != said {
            eprintln!("{now}");
            said = now;
        }
        std::thread::sleep(POLL);
    }
    if opts.json {
        println!("{}", serde_json::json!({ "machine": started.machine }));
    } else {
        println!("Made sandbox {}", started.machine);
    }
    Ok(ExitCode::SUCCESS)
}

fn install_of(client: &mut Client, machine: &str) -> Result<Option<InstallInfo>, String> {
    match client
        .call(&Request::Status)
        .map_err(|error| error.to_string())?
    {
        Reply::Status { install, .. } => Ok(install.filter(|install| install.machine == machine)),
        _ => Err("unexpected reply to status".into()),
    }
}

/// Whole tens of percent, so a log keeps a few lines rather than hundreds.
fn progress(phase: &InstallPhase) -> String {
    match phase {
        InstallPhase::Downloading {
            done_bytes,
            total_bytes,
        } => match done_bytes.saturating_mul(10).checked_div(*total_bytes) {
            Some(tenths) => format!(
                "Downloading {} MB: {}%",
                total_bytes / 1_000_000,
                tenths * 10
            ),
            None => "Downloading".to_owned(),
        },
        InstallPhase::Verifying => "Checking the downloads".to_owned(),
        InstallPhase::Preparing => "Preparing".to_owned(),
        InstallPhase::Failed { message } => message.clone(),
    }
}

/// Runs `command` in the sandbox, booting it if needed, and leaves it running.
fn exec(client: &mut Client, name: &str, command: &[String]) -> Result<ExitCode, String> {
    if command.is_empty() {
        return Err("sandbox run requires a command: sandbox run NAME -- COMMAND".into());
    }
    let done = driving(client, name, |client, lease| {
        client.start(lease)?;
        client.agent_exec(lease, command.to_vec(), None, MAX_EXEC_TIMEOUT_MS)
    })?;
    let written = stdout()
        .write_all(done.stdout.as_bytes())
        .and_then(|()| stderr().write_all(done.stderr.as_bytes()));
    written.map_err(|error| error.to_string())?;
    if done.truncated {
        eprintln!("sheprd-machine-broker: only the end of the output was kept");
    }
    let status = done.status.and_then(|status| u8::try_from(status).ok());
    Ok(ExitCode::from(status.unwrap_or(NO_STATUS)))
}

fn stop(client: &mut Client, name: &str) -> Result<ExitCode, String> {
    driving(client, name, |client, lease| client.stop(lease, false))?;
    println!("Stopped {name}");
    Ok(ExitCode::SUCCESS)
}

fn delete(client: &mut Client, name: &str) -> Result<ExitCode, String> {
    client
        .call(&Request::DeleteMachine {
            owner: person()?,
            machine: name.to_owned(),
        })
        .map_err(|error| error.to_string())?;
    println!("Deleted {name}");
    Ok(ExitCode::SUCCESS)
}

/// Claims sandbox `name` for `work` and lets it go afterwards. An agent that
/// drives it keeps it: this does not take over.
fn driving<T>(
    client: &mut Client,
    name: &str,
    work: impl FnOnce(
        &mut Client,
        &sheprd_machine_broker_client::protocol::LeaseId,
    ) -> sheprd_machine_broker_client::Result<T>,
) -> Result<T, String> {
    let target = ClaimTarget::Machine {
        name: name.to_owned(),
    };
    let lease = client
        .claim(target, person()?, LeasePolicy::default())
        .map_err(|error| error.to_string())?;
    let done = work(client, &lease.lease_id).map_err(|error| error.to_string());
    let released = client.release(&lease.lease_id);
    let done = done?;
    released.map_err(|error| error.to_string())?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_guests_options_are_not_this_programs() {
        let args = words("box --socket /s -- ls --json -- x");
        let (own, command) = split_command(&args);
        assert_eq!(own, words("box --socket /s"));
        assert_eq!(command, words("ls --json -- x"));
        assert!(split_command(&words("box")).1.is_empty());
    }

    #[test]
    fn progress_moves_in_tens_and_takes_an_unknown_size() {
        let downloading = |done_bytes, total_bytes| {
            progress(&InstallPhase::Downloading {
                done_bytes,
                total_bytes,
            })
        };
        assert_eq!(downloading(0, 0), "Downloading");
        assert_eq!(
            downloading(19_000_000, 100_000_000),
            "Downloading 100 MB: 10%"
        );
        assert_eq!(downloading(5, 5), "Downloading 0 MB: 100%");
    }
}
