//! `sheprd-machine-broker sandbox`: making and using headless
//! sandboxes from a shell, through the running broker.

mod credential;
mod forward;
#[cfg(target_os = "linux")]
mod network;
#[cfg(unix)]
mod remote;
mod template;
mod workspace;

use super::{Options, parse_options, resolve_socket};
use sheprd_machine_broker_client::{
    Client,
    protocol::{
        ClaimTarget, InstallInfo, InstallPhase, LeaseId, LeaseInfo, LeasePolicy,
        MAX_EXEC_TIMEOUT_MS, MachineInfo, Owner, OwnerKind, Reply, Request, SANDBOX_IMAGE,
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
        return Err("sandbox requires a subcommand. See sheprd-machine-broker --help".into());
    };
    match action.as_str() {
        "--help" | "-h" | "help" => {
            super::print_usage();
            return Ok(ExitCode::SUCCESS);
        }
        "credential" => return credential::run(rest),
        "forward" => return forward::run(rest),
        #[cfg(target_os = "linux")]
        "network" => return network::run(rest),
        #[cfg(unix)]
        "remote" => return remote::run(rest),
        _ => {}
    }
    // Everything after `--` is the guest's command, so
    // its options are not read as this program's.
    let (own, command) = match action.as_str() {
        "run" | "task" => split_command(rest),
        _ => (rest, &[][..]),
    };
    let opts = parse_options(own)?;
    let mut client = connect(&opts)?;
    match action.as_str() {
        "import" | "diff" => workspace::run(action, &mut client, &opts),
        "list" | "templates" => template::list(&mut client, &opts, action == "templates"),
        "template" => template::save(&mut client, &opts),
        "clone" => template::clone_named(&mut client, &opts),
        "task" => template::task(&mut client, &opts, command),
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
    // An install someone dismissed or replaced is not listed either. Asked
    // anew, as the machine may have come after the last answer's list.
    let Some(machine) = find(client, &started.machine)? else {
        return Err(format!(
            "{} was not made: its install ended before this heard why",
            started.machine
        ));
    };
    check_kind(&machine)?;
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

fn find(client: &mut Client, name: &str) -> Result<Option<MachineInfo>, String> {
    let machines = client.list_machines().map_err(|error| error.to_string())?;
    Ok(machines.into_iter().find(|machine| machine.name == name))
}

/// Refuses a desktop machine, which the broker keeps beside the sandboxes.
fn require_sandbox(client: &mut Client, name: &str) -> Result<(), String> {
    let machine = find(client, name)?.ok_or_else(|| format!("no sandbox is called {name}"))?;
    check_kind(&machine)
}

fn check_kind(machine: &MachineInfo) -> Result<(), String> {
    if machine.sandbox {
        Ok(())
    } else {
        Err(format!(
            "{} is not a sandbox: use it in Sheprd or Sheprd VM",
            machine.name
        ))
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
    write_output(&done)
}

fn write_output(done: &sheprd_machine_protocol::Exec) -> Result<ExitCode, String> {
    let written = stdout()
        .write_all(done.stdout.as_bytes())
        .and_then(|()| stderr().write_all(done.stderr.as_bytes()));
    written.map_err(|error| error.to_string())?;
    if done.truncated {
        eprintln!("sheprd-machine-broker: only the end of the output was kept");
    }
    Ok(command_status(done))
}

fn command_status(done: &sheprd_machine_protocol::Exec) -> ExitCode {
    let status = done.status.and_then(|status| u8::try_from(status).ok());
    ExitCode::from(status.unwrap_or(NO_STATUS))
}

fn stop(client: &mut Client, name: &str) -> Result<ExitCode, String> {
    driving(client, name, |client, lease| client.stop(lease, false))?;
    println!("Stopped {name}");
    Ok(ExitCode::SUCCESS)
}

fn delete(client: &mut Client, name: &str) -> Result<ExitCode, String> {
    require_sandbox(client, name)?;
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
    work: impl FnOnce(&mut Client, &LeaseId) -> sheprd_machine_broker_client::Result<T>,
) -> Result<T, String> {
    require_sandbox(client, name)?;
    let target = ClaimTarget::Machine {
        name: name.to_owned(),
    };
    let lease = client
        .claim(target, person()?, LeasePolicy::default())
        .map_err(|error| error.to_string())?;
    with_sandbox(client, &lease, |client, id| {
        work(client, id).map_err(|e| e.to_string())
    })
}

/// Release on validation, transfer and command errors too. The broker also
/// expires leases if the connection breaks or the CLI is interrupted.
fn with_sandbox<T>(
    client: &mut Client,
    lease: &LeaseInfo,
    work: impl FnOnce(&mut Client, &LeaseId) -> Result<T, String>,
) -> Result<T, String> {
    let result =
        require_sandbox(client, &lease.machine).and_then(|()| work(client, &lease.lease_id));
    let released = client.release(&lease.lease_id);
    let value = result?;
    released.map_err(|e| e.to_string())?;
    Ok(value)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
