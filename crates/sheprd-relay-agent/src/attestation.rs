//! P-256 route-key attestation for peer-mediated desktop enrollment, shared
//! between `sheprd-relay-agent` and `sheprd-remote-control` so both sign and
//! verify the exact same canonical transcript.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
pub use p256::ecdsa::SigningKey;
use p256::ecdsa::{
    Signature, VerifyingKey,
    signature::{Signer as _, Verifier as _},
};
use serde::{Deserialize, Serialize};
use sheprd_relay::RouteId;

/// Domain prefix signed by a target host's P-256 route key in [`message`].
pub const DESKTOP_ENROLL_PREFIX: &[u8] = b"sheprd-desktop-enroll-v1";

/// Cryptographic binding signed by a target host's P-256 route key over its
/// enrollment answer and the enrolling desktop's dial and tunnel public keys.
/// Proves that the holder of `route`'s private key endorsed `identity`, `user`,
/// `relays`, and `host_keys` for this specific desktop.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopAttestation {
    /// Target's P-256 route verifying key, SEC1 compressed (33 bytes), base64url.
    pub route_key: String,
    /// ECDSA P-256 SHA-256 signature (`r || s`, 64 bytes) over [`message`], base64url.
    pub signature: String,
}

/// Canonical byte transcript signed by the target's route key to bind its
/// enrollment answer to `dial` and `tunnel` (the enrolling desktop's public
/// keys).
#[must_use]
pub fn message(
    route: &str,
    identity: &str,
    user: &str,
    dial: &str,
    tunnel: &str,
    relays: &[String],
    host_keys: &[String],
) -> Option<Vec<u8>> {
    fn push_text(out: &mut Vec<u8>, text: &str) -> Option<()> {
        let len = u16::try_from(text.len()).ok()?;
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(text.as_bytes());
        Some(())
    }
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(DESKTOP_ENROLL_PREFIX);
    for field in [route, identity, user, dial, tunnel] {
        push_text(&mut out, field)?;
    }
    let mut sorted_relays: Vec<&str> = relays.iter().map(String::as_str).collect();
    sorted_relays.sort_unstable();
    out.extend_from_slice(&u16::try_from(sorted_relays.len()).ok()?.to_be_bytes());
    for relay in sorted_relays {
        push_text(&mut out, relay)?;
    }
    let mut sorted_keys: Vec<&str> = host_keys.iter().map(String::as_str).collect();
    sorted_keys.sort_unstable();
    out.extend_from_slice(&u16::try_from(sorted_keys.len()).ok()?.to_be_bytes());
    for key in sorted_keys {
        push_text(&mut out, key)?;
    }
    Some(out)
}

/// Signs [`message`] with `signing` (the target host's P-256 route key).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn sign(
    signing: &SigningKey,
    route: &str,
    identity: &str,
    user: &str,
    dial: &str,
    tunnel: &str,
    relays: &[String],
    host_keys: &[String],
) -> Option<DesktopAttestation> {
    let bytes = message(route, identity, user, dial, tunnel, relays, host_keys)?;
    let signature: Signature = signing.sign(&bytes);
    let route_key = signing.verifying_key().to_sec1_point(true);
    Some(DesktopAttestation {
        route_key: URL_SAFE_NO_PAD.encode(route_key.as_bytes()),
        signature: URL_SAFE_NO_PAD.encode(signature.to_bytes()),
    })
}

/// Verifies `att` against `route`, `identity`, `user`, `relays`, `host_keys`,
/// and the enrolling desktop's `dial` and `tunnel` keys, checking that
/// `RouteId::of(att.route_key) == route`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn verify(
    att: &DesktopAttestation,
    route: &str,
    identity: &str,
    user: &str,
    dial: &str,
    tunnel: &str,
    relays: &[String],
    host_keys: &[String],
) -> bool {
    let Some(expected_route) = RouteId::parse(route) else {
        return false;
    };
    let (Ok(key_bytes), Ok(sig_bytes)) = (
        URL_SAFE_NO_PAD.decode(&att.route_key),
        URL_SAFE_NO_PAD.decode(&att.signature),
    ) else {
        return false;
    };
    if key_bytes.len() != 33 || sig_bytes.len() != 64 {
        return false;
    }
    let (Ok(verifying_key), Ok(signature)) = (
        VerifyingKey::from_sec1_bytes(&key_bytes),
        Signature::from_slice(&sig_bytes),
    ) else {
        return false;
    };
    if RouteId::of(&verifying_key) != expected_route {
        return false;
    }
    let Some(bytes) = message(route, identity, user, dial, tunnel, relays, host_keys) else {
        return false;
    };
    verifying_key.verify(&bytes, &signature).is_ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
