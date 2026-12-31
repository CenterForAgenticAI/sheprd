//! Explicit, one-command delivery of an already scoped token. Only the
//! receiver and public rendezvous details travel in a broker Exec request.

use super::ExitCode;

#[cfg(target_os = "linux")]
mod linux;

const HELP: &str = "Usage: sheprd-machine-broker sandbox credential NAME --scoped-stdin --ttl SECONDS [--socket PATH] -- /absolute/command [ARG...]
Pipe one already scoped, short-lived token to a trusted local Linux Firecracker sandbox.
Use 1–300 seconds for the delivery and execution budget. The issuer must enforce scope and expiry.
The command receives the token on stdin without a newline. Both output streams are discarded.
Never pass a secret in an argument or use host keys. See docs/sandbox-credential.md.";

pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    #[cfg(target_os = "linux")]
    {
        linux::run(args)
    }
    #[cfg(not(target_os = "linux"))]
    Err("sandbox credentials require a local Linux Firecracker host".into())
}
