//! Enrolling a desktop over SSH through relays (`control::desktop::DesktopEnroll`):
//! adds the desktop's dial and tunnel keys to `devices.json` and writes its
//! loopback-restricted SSH key to `~/.ssh/authorized_keys`, so it reaches this
//! computer's SSH server through the daemon's relay listeners without needing a
//! Bluetooth pairing code.

use super::{
    Auth, Error, NewDevice, PublicKey, Result, device_name, devices::RelayKeys, encode,
    random_bytes, random_id,
};
use crate::{
    control::{DeviceId, desktop::DesktopEnroll},
    ssh_access::SshKey,
};

impl Auth {
    /// On a host: admits a desktop reached over SSH (directly or through
    /// another connected host) so it can open SSH sessions through this
    /// computer's relays. Re-enrolling the same desktop (matching both its
    /// dial and tunnel keys on an existing desktop record) refreshes its
    /// `authorized_keys` line and keeps its device record. Blocking.
    pub(crate) fn enroll_desktop(
        &mut self,
        enroll: &DesktopEnroll,
        now_ms: u64,
    ) -> Result<DeviceId> {
        let name = device_name(&enroll.name)?;
        let via = device_name(&enroll.via)?;
        let relay = RelayKeys {
            dial: enroll.dial.clone(),
            tunnel: enroll.tunnel.clone(),
        };
        let (Some(dial), Some(tunnel)) = (relay.dial_key(), relay.tunnel_key()) else {
            return Err(Error::InvalidKey);
        };
        let ssh = SshKey::parse(&enroll.ssh_key)?;
        let keys = self
            .ssh_access
            .as_ref()
            .map(|access| &access.keys)
            .ok_or(crate::ssh_access::Error::Unsupported)?;

        // Same desktop re-enrolling: both keys match an existing desktop
        // record, so refresh its loopback authorized_keys line and keep it.
        let existing = self.devices.records().iter().find_map(|record| {
            let other = record.relay.as_ref()?;
            let same = record.ssh.is_some()
                && other.dial_key() == Some(dial)
                && other.tunnel_key() == Some(tunnel);
            same.then(|| record.id.clone())
        });
        if let Some(id) = existing {
            keys.allow(&id, &ssh)?;
            self.devices.set_ssh(&id, ssh)?;
            return Ok(id);
        }

        // A desktop never signs into the HTTP API: mint a fresh public key and
        // discard its private half, matching `desktop::claim::body`.
        let device_key = loop {
            if let Ok(secret) = p256::SecretKey::from_slice(&random_bytes::<32>()?) {
                break PublicKey::parse(&encode(&secret.public_key().to_sec1_bytes()))?;
            }
        };
        let id = DeviceId(random_id()?);
        // The key goes in before the device is kept, and comes out again if
        // keeping it fails, so neither outlives the other.
        keys.allow(&id, &ssh)?;
        self.devices
            .add_with(
                NewDevice {
                    app: None,
                    fleet: None,
                    id: id.clone(),
                    name,
                    public_key: device_key,
                    relay: Some(relay),
                    ssh: Some(ssh),
                },
                now_ms,
                Some(via),
                super::links::HostGrant::default(),
                false,
            )
            .inspect_err(|_| {
                let _ = keys.remove(&id);
            })?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests;
