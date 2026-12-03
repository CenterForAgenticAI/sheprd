//! `sheprd-remote-control desktop-pair`: what Sheprd and the child say to
//! each other on stdio while this computer adds a nearby Sheprd over
//! Bluetooth (`docs/relay-plan.md`, Adding a nearby Sheprd from another
//! network). One JSON object per line each way.
//!
//! Sheprd carries Bluetooth: it writes each [`PairOutput::Frame`] to the
//! other computer's `pair` characteristic and hands back what that computer
//! answers as [`PairInput::Frame`]. The child does everything else: the code
//! exchange, the claim through the other computer's relays, and saving the
//! machine. Closing its input cancels.
//!
//! Run with `--link`, it adds a Sheprd from a pairing link instead
//! (`super::pairing_link`): its first input is [`PairInput::Link`], no
//! frame is carried, it answers [`PairOutput::Linked`] in place of
//! [`PairOutput::Code`], and the code both screens show comes with
//! [`PairOutput::Claimed`].

use super::fleet::bluetooth::{ApprovedFleet, ClaimFleet, Hint};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
use serde::{Deserialize, Serialize};
use sheprd_relay::RouteId;

/// Domain prefix signed by a target host's P-256 route key in
/// [`DesktopEnrolled::attestation_message`].
pub const DESKTOP_ENROLL_ATTESTATION_PREFIX: &[u8] = b"sheprd-desktop-enroll-v1";

/// The largest frame either side carries: what the Bluetooth helper takes.
pub const MAX_FRAME: usize = 4096;
/// The longest line either side writes: a base64 frame and its envelope,
/// or a fleet bundle (at most `fleet::MAX_OP`) and its two signatures.
pub const MAX_LINE: usize = 32 * 1024;

/// From Sheprd to the child.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum PairInput {
    /// What the other computer answered over Bluetooth, base64.
    Frame { data: String },
    /// What the claim asks of the fleet, decided once both screens show
    /// the code: the child waits for it before claiming. `None` pairs
    /// only.
    Claim {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fleet: Option<ClaimFleet>,
    },
    /// The pairing link the person pasted, with `--link`: never on the
    /// command line, where other users could read it.
    Link { link: String },
}

/// From the child to Sheprd.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum PairOutput {
    /// A message for the other computer over Bluetooth, base64.
    Frame { data: String },
    /// The code both screens show, and the other computer's name. The
    /// child then waits for [`PairInput::Claim`].
    Code {
        code: String,
        computer: String,
        /// The other computer's fleet, when it is a member of one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fleet: Option<Hint>,
        /// The pairing's token, hashed (`bluetooth::pairing_digest`),
        /// base64url: what a joiner's bundle is bound to (`Ask::Joining`).
        pairing: String,
    },
    /// What a pairing link names, with `--link`: the child then waits for
    /// [`PairInput::Claim`], as after [`PairOutput::Code`]; the code comes
    /// once the other computer takes the claim.
    Linked {
        computer: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fleet: Option<Hint>,
        /// As [`PairOutput::Code`]'s.
        pairing: String,
    },
    /// The claim reached the other computer through a relay; its user
    /// compares codes and answers there. `code` is the one it shows, which
    /// a claim from a pairing link learns only now.
    Claimed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
    /// Allowed: the machine is saved and reachable as `target`.
    Paired {
        target: String,
        label: String,
        /// What became of the fleet, checked by the child: this computer
        /// joined the other's (`Joined`), or the other computer's bundle,
        /// bound to this pairing, for this computer to admit (`Joining`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fleet: Option<ApprovedFleet>,
    },
    /// Why pairing stopped, for the person.
    Failed { message: String },
}

impl PairInput {
    pub fn frame(data: &[u8]) -> Self {
        Self::Frame {
            data: STANDARD.encode(data),
        }
    }
}

impl PairOutput {
    pub fn frame(data: &[u8]) -> Self {
        Self::Frame {
            data: STANDARD.encode(data),
        }
    }
}

/// A frame's bytes, when it is base64 of at most [`MAX_FRAME`] bytes.
pub fn frame_bytes(data: &str) -> Option<Vec<u8>> {
    let bytes = STANDARD.decode(data).ok()?;
    (bytes.len() <= MAX_FRAME).then_some(bytes)
}

/// This computer's public keys for reaching another machine through relays,
/// printed by `sheprd-remote-control desktop-keys`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopKeys {
    /// P-256 dial key, SEC1 compressed, base64url.
    pub dial: String,
    /// X25519 tunnel static public key, base64url.
    pub tunnel: String,
    /// `ssh-ed25519 BASE64` public key this computer logs in with.
    pub ssh_key: String,
    /// This computer's own relay host id (first 8 bytes of its route, hex),
    /// when a relay route key already exists here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_route_id: Option<String>,
}

/// Asks another machine's daemon (over SSH, directly or through another
/// connected host) to admit this desktop over its relays (`desktop-enroll`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopEnroll {
    /// This computer's name, shown beside the device on the target host.
    pub name: String,
    /// The computer that vouched for it, shown beside the device.
    pub via: String,
    /// P-256 dial key, SEC1 compressed, base64url.
    pub dial: String,
    /// X25519 tunnel static public key, base64url.
    pub tunnel: String,
    /// `ssh-ed25519 BASE64` public key to write with loopback restriction.
    pub ssh_key: String,
    /// Optional relays to share if the target listens on none yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_offer: Option<super::relays::Offer>,
}

/// Cryptographic binding signed by the target host's P-256 route key over its
/// enrollment answer and the enrolling desktop's dial and tunnel public keys.
/// Proves that the holder of `route`'s private key endorsed `identity`, `user`,
/// `relays`, and `host_keys` for this specific desktop.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopAttestation {
    /// Target's P-256 route verifying key, SEC1 compressed (33 bytes), base64url.
    pub route_key: String,
    /// ECDSA P-256 SHA-256 signature (`r || s`, 64 bytes) over
    /// [`DesktopEnrolled::attestation_message`], base64url.
    pub signature: String,
}

/// What a target machine answers to `desktop-enroll`: everything this
/// computer needs to reach it through its relays (`desktop-save`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopEnrolled {
    /// What the target calls itself.
    pub computer: String,
    /// Its tunnel identity to pin: X25519 then ML-KEM-768, base64url.
    pub identity: String,
    /// The relays it listens on, nearest first.
    pub relays: Vec<String>,
    /// Its route, base64url.
    pub route: String,
    /// The SSH account to log in as.
    pub user: String,
    /// Its SSH host public keys (`TYPE BASE64`), pinned strictly.
    pub host_keys: Vec<String>,
    /// Optional P-256 route-key signature binding `route`, `identity`, `user`,
    /// `relays`, and `host_keys` to the enrolling desktop's keys. Always
    /// attached by `sheprd-remote-control desktop-enroll`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attestation: Option<DesktopAttestation>,
}

impl DesktopEnrolled {
    /// Canonical byte transcript signed by the target's route key to bind its
    /// enrollment response to `dial` and `tunnel` (the enrolling desktop's
    /// public keys).
    #[must_use]
    pub fn attestation_message(&self, dial: &str, tunnel: &str) -> Option<Vec<u8>> {
        fn push_text(out: &mut Vec<u8>, text: &str) -> Option<()> {
            let len = u16::try_from(text.len()).ok()?;
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(text.as_bytes());
            Some(())
        }
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(DESKTOP_ENROLL_ATTESTATION_PREFIX);
        for field in [&self.route, &self.identity, &self.user, dial, tunnel] {
            push_text(&mut out, field)?;
        }
        let mut relays: Vec<&str> = self.relays.iter().map(String::as_str).collect();
        relays.sort_unstable();
        out.extend_from_slice(&u16::try_from(relays.len()).ok()?.to_be_bytes());
        for relay in relays {
            push_text(&mut out, relay)?;
        }
        let mut host_keys: Vec<&str> = self.host_keys.iter().map(String::as_str).collect();
        host_keys.sort_unstable();
        out.extend_from_slice(&u16::try_from(host_keys.len()).ok()?.to_be_bytes());
        for key in host_keys {
            push_text(&mut out, key)?;
        }
        Some(out)
    }

    /// Whether [`Self::attestation`] carries a valid P-256 route key whose
    /// [`RouteId`] matches [`Self::route`] and a valid ECDSA signature over
    /// [`Self::attestation_message`] for `dial` and `tunnel`.
    #[must_use]
    pub fn verify_attestation(&self, dial: &str, tunnel: &str) -> bool {
        let Some(att) = &self.attestation else {
            return false;
        };
        let Some(expected_route) = RouteId::parse(&self.route) else {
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
        let Some(message) = self.attestation_message(dial, tunnel) else {
            return false;
        };
        verifying_key.verify(&message, &signature).is_ok()
    }
}

/// What `sheprd-remote-control desktop-save` prints once the relay record
/// and known hosts file are written locally.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopSaved {
    /// `USER@r-ID.sheprd.invalid`
    pub target: String,
    /// Display label from the target machine.
    pub label: String,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
