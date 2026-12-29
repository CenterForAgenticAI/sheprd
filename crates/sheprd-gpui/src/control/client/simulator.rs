//! `simulator`: this Mac's iOS Simulators, live in browser tabs. A pinned
//! `serve-sim` streams each one on this computer's loopback; the page then
//! opens as any other, through a forward when the window is elsewhere.
use super::{Context, Output};
use crate::cli::control::SimulatorCommand;
#[cfg(unix)]
use crate::{browser::WebUrl, control::protocol::Page};

#[cfg(unix)]
mod devices;
#[cfg(unix)]
mod package;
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

/// `failed`, also naming the devices `opened` before it, whose live views stay
/// open: opening those again is not needed.
#[cfg(unix)]
fn after<'a>(
    opened: impl Iterator<Item = &'a devices::Device>,
    failed: crate::Error,
) -> crate::Error {
    let opened: Vec<_> = opened
        .map(|device| format!("{} ({})", device.name, device.udid))
        .collect();
    if opened.is_empty() {
        return failed;
    }
    let opened = format!("Already open: {}", opened.join(", "));
    match failed {
        crate::Error::Control(crate::control::Error::Rejected { code, message }) => {
            error(code, format!("{message}. {opened}"))
        }
        // Any other error keeps its type, which its exit status comes from.
        failed => {
            eprintln!("{opened}");
            failed
        }
    }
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
            let mut opened: Vec<(&devices::Device, u16, bool, Output)> = Vec::new();
            for device in chosen {
                // Progress, on stderr so that JSON on stdout stays whole.
                eprintln!("Starting the live view of {}…", device.name);
                let shown = host.show(device, |port, token| {
                    // The page trades the token for a cookie. A fragment is
                    // never sent to a server, and Sheprd never shows this one.
                    let shown = server::address(port);
                    let page = Page::Url(WebUrl::signing_in(&shown, &format!("token={token}")));
                    super::browser::open_page(page, &shown, None, focus, placement, context)
                });
                let (served, fresh, answer) = shown
                    .map_err(|error| after(opened.iter().map(|(device, ..)| *device), error))?;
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
