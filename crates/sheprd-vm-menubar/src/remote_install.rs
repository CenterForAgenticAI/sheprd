//! The CLI and All hosts use the same verified release and SSH workflow.

use sheprd_machine_broker::inventory::{
    self,
    install::{self, Outcome},
};
use std::{
    error::Error,
    thread,
    time::{Duration, Instant},
};

/// Blocking. Requires explicit confirmation of the SSH destination.
pub fn run(
    host: &str,
    mut progress: impl FnMut(String),
) -> Result<&'static str, Box<dyn Error + Send + Sync>> {
    progress("Checking the SSH host…".to_owned());
    let target = install::probe(host)?;
    progress("Finding a signed release…".to_owned());
    let mut last = None;
    let archive = sheprd_updater::vm_install::download(target, |received, total| {
        let percent = received
            .saturating_mul(100)
            .checked_div(total)
            .unwrap_or_default();
        if last != Some(percent) {
            last = Some(percent);
            progress(format!("Downloading Sheprd VM · {percent}%"));
        }
    })?;
    progress("Sending the verified release and installing…".to_owned());
    let outcome = install::send(host, target, &archive.sha256, archive.file)?;
    if outcome == Outcome::Started {
        progress("Waiting for the VM broker…".to_owned());
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(4) {
            thread::sleep(Duration::from_millis(750));
            if let Ok(inventory::Status::Broker { .. }) = inventory::status(host) {
                return Ok("Sheprd VM installed and connected.");
            }
        }
    }
    Ok(if target.ends_with("darwin") {
        "Installed. Open ~/Applications/Sheprd VM.app in a desktop session to connect."
    } else {
        "Installed. Run ~/.local/opt/sheprd-vm/sheprd-vm-menubar on the host to connect."
    })
}
