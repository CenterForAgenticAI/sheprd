//! `simulator`: this Mac's iOS Simulators, live in browser tabs. A pinned
//! `serve-sim` streams each one on this computer's loopback; the page then
//! opens as any other, through a forward when the window is elsewhere.
use super::{Context, Output};
use crate::cli::control::SimulatorCommand;

#[cfg(unix)]
mod devices;
#[cfg(unix)]
mod server;
#[cfg(all(test, unix))]
mod tests;

fn error(code: super::ErrorCode, message: impl Into<String>) -> crate::Error {
    crate::control::Error::Rejected {
        code,
        message: message.into(),
    }
    .into()
}

pub(super) fn run(command: SimulatorCommand, context: &Context) -> crate::Result<Output> {
    #[cfg(unix)]
    if cfg!(target_os = "macos") {
        return on_mac(command, context, &server::Host::new()?);
    }
    let _ = (command, context);
    Err(error(
        super::ErrorCode::Unsupported,
        "iOS Simulators run on a Mac: run this command in a terminal or chat on one",
    ))
}

#[cfg(unix)]
fn on_mac(
    command: SimulatorCommand,
    context: &Context,
    host: &server::Host,
) -> crate::Result<Output> {
    let known = devices::available(&host.xcrun)?;
    match command {
        SimulatorCommand::List => list(&known, host),
        SimulatorCommand::Open {
            devices,
            focus,
            placement,
        } => {
            // Every name is settled before anything starts.
            let chosen = devices::choose(&known, &devices)?;
            let mut opened = Vec::new();
            for device in chosen {
                if !context.json {
                    eprintln!("Starting the live view of {}…", device.name);
                }
                let (served, fresh) = host.serve(device)?;
                let url = format!("http://localhost:{}/", served.port);
                let shown = super::browser::open(&url, None, focus, placement, context);
                let answer = match shown {
                    Ok(answer) => answer,
                    Err(error) => {
                        // Nobody can see it, so nothing is left running.
                        if fresh {
                            host.stop(&device.udid)?;
                        }
                        return Err(error);
                    }
                };
                opened.push((device, served.port, fresh, answer));
            }
            let text = opened
                .iter()
                .map(|(device, _, _, answer)| format!("{}: {}", device.name, answer.text))
                .collect::<Vec<_>>()
                .join("\n");
            let json: Vec<_> = opened
                .iter()
                .map(|(device, port, fresh, answer)| {
                    serde_json::json!({
                        "udid": device.udid,
                        "name": device.name,
                        "port": port,
                        "started": fresh,
                        "page": answer.json,
                    })
                })
                .collect();
            Output::data(text, &serde_json::json!({ "simulators": json }))
        }
        SimulatorCommand::Stop { devices } => {
            let udids = if devices.is_empty() {
                host.served()?
            } else {
                devices::named(&known, &devices)?
                    .into_iter()
                    .map(|device| device.udid.clone())
                    .collect()
            };
            let mut stopped = Vec::new();
            for udid in udids {
                if host.stop(&udid)? {
                    stopped.push(udid);
                }
            }
            let json = serde_json::json!({ "stopped": stopped });
            if stopped.is_empty() {
                return Ok(Output::data("No live simulator view was running", &json)?.nothing());
            }
            Output::data(
                format!(
                    "Stopped {} live view(s); the simulators keep running",
                    stopped.len()
                ),
                &json,
            )
        }
    }
}

#[cfg(unix)]
fn list(known: &[devices::Device], host: &server::Host) -> crate::Result<Output> {
    let mut rows = Vec::new();
    let mut lines = Vec::new();
    for device in known {
        let port = host.running(&device.udid)?.map(|served| served.port);
        let live = port.map_or_else(String::new, |port| format!("  live on port {port}"));
        lines.push(format!(
            "{}  {}  {}  {}{live}",
            device.udid, device.name, device.runtime, device.state
        ));
        rows.push(serde_json::json!({
            "udid": device.udid,
            "name": device.name,
            "runtime": device.runtime,
            "booted": device.booted(),
            "port": port,
        }));
    }
    let json = serde_json::json!({ "simulators": rows });
    if rows.is_empty() {
        return Ok(Output::data("Xcode has no iOS Simulators on this Mac", &json)?.nothing());
    }
    Output::data(lines.join("\n"), &json)
}
