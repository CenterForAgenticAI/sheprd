//! A foreground, loopback-only TCP preview. The broker grants and monitors
//! ownership. Browser bytes never pass through an agent command.

use std::process::ExitCode;

const USAGE: &str = "sheprd-machine-broker sandbox forward NAME GUEST_PORT [--local-port PORT] [--socket PATH] [--json]";

pub(super) fn run(args: &[String]) -> Result<ExitCode, String> {
    if matches!(args, [arg] if arg == "--help" || arg == "-h") {
        println!(
            "{USAGE}\nForward 127.0.0.1 on this computer to 127.0.0.1 in a Linux Firecracker sandbox.\nThe OS picks a free local port by default. Press Ctrl-C to stop."
        );
        return Ok(ExitCode::SUCCESS);
    }
    #[cfg(target_os = "linux")]
    return relay::run(args);
    #[cfg(not(target_os = "linux"))]
    Err("sandbox forwarding requires Firecracker on Linux".into())
}

#[cfg(target_os = "linux")]
mod relay;
