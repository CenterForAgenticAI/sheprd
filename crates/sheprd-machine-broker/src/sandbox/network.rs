//! Local host policy. This is deliberately unavailable to an MCP caller.

use super::*;
use sheprd_machine_broker::HostBackend;
use sheprd_machine_host::Name;

const HELP: &str = "\
sheprd-machine-broker sandbox network NAME [MODE] [--socket PATH] [--json]
Without MODE, show the current policy. A grant starts the sandbox if needed
and lasts until the sandbox stops or the policy changes.
  offline                 Disconnect current sessions and deny access
  restricted DOMAIN...    Exact public DNS names on HTTP 80 and HTTPS 443
  public                  Public internet on HTTP 80 and HTTPS 443
  private IPv4:PORT...    Only these exact RFC 1918 endpoints, excluding the host";

pub(super) fn run(rest: &[String]) -> Result<ExitCode, String> {
    if rest
        .iter()
        .any(|arg| matches!(arg.as_str(), "-h" | "--help"))
    {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    let mut opts = Options::default();
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" if opts.socket.is_none() => {
                opts.socket = Some(args.next().ok_or("--socket requires a path")?.into());
            }
            "--json" if !opts.json => opts.json = true,
            other if other.starts_with('-') => return Err(HELP.into()),
            _ => opts.positional.push(arg.clone()),
        }
    }
    let (raw, change) = opts.positional.split_first().ok_or(HELP)?;
    let name = Name::try_from(raw.clone()).map_err(|error| error.to_string())?;
    let socket = resolve_socket(&opts)?;
    let mut client = connect(&opts)?;
    require_sandbox(&mut client, raw)?;
    let mut guard = client
        .claim_guard(
            ClaimTarget::Machine { name: raw.clone() },
            person()?,
            LeasePolicy::default(),
        )
        .map_err(|error| error.to_string())?;
    let lease = guard.lease_id().cloned().ok_or("missing sandbox lease")?;
    let policy = HostBackend::sandbox_network(guard.client(), &lease, &name, &socket, change)
        .map_err(|error| error.to_string())?;
    guard.release().map_err(|error| error.to_string())?;
    if opts.json {
        println!("{}", serde_json::json!({"machine":raw, "network":policy}));
    } else {
        println!("{name} network is {policy}");
    }
    Ok(ExitCode::SUCCESS)
}
