//! A short, non-preempting lease for the sandbox resource editor.

use super::{MenuController, machine_ops::button_owner};
use sheprd_machine_broker_client::{
    Client, Error, Result,
    protocol::{ClaimTarget, LeaseId, LeasePolicy, Reply, Request},
};
use sheprd_machine_host::Patch;

impl MenuController {
    /// Returns blocking work for the background executor. An empty patch
    /// reads the settings. No lease is held while the person edits them.
    pub fn sandbox_resources(
        &self,
        name: String,
        patch: Patch,
    ) -> impl FnOnce() -> Result<(u16, u16)> + Send + 'static + use<> {
        let socket = self.socket_path.clone();
        move || {
            let mut client = Client::connect(&socket)?;
            let target = ClaimTarget::Machine { name: name.clone() };
            let mut lease = client.claim_guard(target, button_owner(), LeasePolicy::default())?;
            let id = lease
                .lease_id()
                .cloned()
                .ok_or(Error::Protocol("missing resource lease"))?;
            let settings = configure(lease.client(), &name, id, patch)?;
            lease.release()?;
            Ok(settings)
        }
    }
}

fn configure(
    client: &mut Client,
    name: &str,
    lease_id: LeaseId,
    patch: Patch,
) -> Result<(u16, u16)> {
    // The name may have been reused since the sheet opened. Check under the lease.
    if !client
        .list_machines()?
        .iter()
        .any(|m| m.name == name && m.sandbox)
    {
        return Err(Error::Protocol(
            "the selected sandbox is no longer available",
        ));
    }
    match client.call(&Request::Configure {
        lease_id,
        cpus: patch.cpus,
        memory_gib: patch.memory_gib,
        display: None,
    })? {
        Reply::Settings {
            cpus, memory_gib, ..
        } => Ok((cpus, memory_gib)),
        _ => Err(Error::Protocol("expected sandbox settings")),
    }
}
