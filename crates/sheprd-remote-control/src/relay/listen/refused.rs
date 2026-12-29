//! Dials a relay turned away because this computer does not name their
//! key ([`sheprd_relay::wire::Refused`]). They are logged here, where the
//! key can be put to a paired device's or fleet computer's name, and
//! nowhere on the relay: a device that keeps dialing with a key this
//! computer dropped shows up by name, or else by its key's fingerprint.

use sheprd_relay::wire::{Key, Refused, key_fingerprint};

pub(super) fn log(state: &crate::web::State, relay: &str, refused: &Refused) {
    let key = key_fingerprint(&refused.key);
    match known(state, &refused.key) {
        Some(name) => tracing::warn!(
            relay,
            key = %key,
            name = %name,
            refused = refused.count,
            "a relay turned away a known device or computer: its key is not among those this computer lets dial"
        ),
        None => tracing::info!(
            relay,
            key = %key,
            refused = refused.count,
            "a relay turned away a dial from a key this computer does not know"
        ),
    }
}

/// The name of the paired device or fleet computer that holds `key`.
fn known(state: &crate::web::State, key: &Key) -> Option<String> {
    let device = state
        .auth()
        .devices()
        .records()
        .iter()
        .find(|record| {
            record
                .relay
                .as_ref()
                .and_then(|keys| keys.dial_key())
                .is_some_and(|dial| dial == *key)
        })
        .map(|record| record.name.clone());
    if device.is_some() {
        return device;
    }
    let fleet = state.fleet.as_ref()?;
    let inner = fleet.inner();
    let log = inner.log.as_ref()?;
    log.state()
        .members
        .values()
        .find(|member| member.bundle.dial == *key)
        .map(|member| member.bundle.name.clone())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
