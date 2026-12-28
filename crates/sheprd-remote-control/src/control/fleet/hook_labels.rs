//! Where each computer of the fleet takes webhooks
//! (`docs/webhooks-plan.md`, Many computers): the names its hook URLs start
//! with, `HOOKS.HOST.ZONE` or `RELAY/hooks/ROUTE`, so another computer can
//! say whose a repository's webhook is. Never a hook's token or secret, nor
//! the secret in a computer's address on a relay.
//!
//! Each computer signs its own with its fleet key, and any member may pass
//! them on, so the tree the fleet syncs along carries them and none can
//! speak for another. They stay out of the signed log: only the newest
//! counts, and an older build would refuse the whole log for an operation
//! it cannot read.

use super::{DOMAIN, Error, FleetId, Log, MAX_SKEW_MS, MemberId, Result};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey, signature::Signer, signature::Verifier};
use serde::{Deserialize, Serialize};

/// The [`super::exchange::LEVEL`] that reads
/// [`super::exchange::Message::HookLabels`].
pub const HOOK_LABELS_LEVEL: u8 = 6;
/// Names one computer shares: the one it uses now and those before it, as
/// a webhook made on an earlier relay is still its own.
pub const MAX_HOSTS: usize = 8;
/// The largest payload: [`MAX_HOSTS`] DNS names, and room for the rest.
pub const MAX_PAYLOAD: usize = 4 * 1024;
pub const SIGNATURE_LEN: usize = 64;

const CONTEXT: &[u8] = b"hook-labels";

/// What one computer says, as JSON. A field a later build adds is read
/// past, and passed on, as the signed bytes travel unchanged.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Payload {
    member: String,
    at: u64,
    hosts: Vec<String>,
}

/// One computer's names as they travel: signed, not checked yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signed {
    pub payload: Vec<u8>,
    pub signature: [u8; SIGNATURE_LEN],
}

/// One computer's names, checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Labels {
    pub member: MemberId,
    /// The signer's clock when it signed; a higher one replaces it.
    pub at: u64,
    pub hosts: Vec<String>,
}

impl Signed {
    /// `hosts` as `member`'s of `fleet`, signed with its fleet key.
    pub fn new(fleet: FleetId, labels: &Labels, key: &SigningKey) -> Result<Self> {
        let payload = serde_json::to_vec(&Payload {
            member: labels.member.to_string(),
            at: labels.at,
            hosts: labels.hosts.clone(),
        })
        .map_err(|_| Error::Encoding)?;
        let signature: Signature = key.sign(&message(fleet, &payload));
        Ok(Self {
            payload,
            signature: signature.to_bytes().into(),
        })
    }

    /// What it says, when every bound holds; whether its member said it is
    /// [`Self::verify`]'s to tell.
    pub fn read(&self) -> Result<Labels> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(Error::Bounds);
        }
        let payload: Payload =
            serde_json::from_slice(&self.payload).map_err(|_| Error::Encoding)?;
        if payload.hosts.len() > MAX_HOSTS {
            return Err(Error::Bounds);
        }
        if !payload
            .hosts
            .iter()
            .all(|host| crate::hooks::valid_host(host))
        {
            return Err(Error::Invalid);
        }
        Ok(Labels {
            member: MemberId::from_hex(&payload.member).ok_or(Error::Encoding)?,
            at: payload.at,
            hosts: payload.hosts,
        })
    }

    /// What it says, once a live member of `log`'s fleet is found to have
    /// signed it, no later than `now_ms` allows.
    pub fn verify(&self, log: &Log, now_ms: u64) -> Result<Labels> {
        let labels = self.read()?;
        if labels.at > now_ms.saturating_add(MAX_SKEW_MS) {
            return Err(Error::Future);
        }
        let member = log
            .state()
            .members
            .get(&labels.member)
            .ok_or(Error::Signer)?;
        let key =
            VerifyingKey::from_sec1_bytes(&member.bundle.key).map_err(|_| Error::Signature)?;
        let signature = Signature::from_slice(&self.signature).map_err(|_| Error::Signature)?;
        key.verify(&message(log.fleet(), &self.payload), &signature)
            .map_err(|_| Error::Signature)?;
        Ok(labels)
    }
}

fn message(fleet: FleetId, payload: &[u8]) -> Vec<u8> {
    [DOMAIN, CONTEXT, &fleet.0, payload].concat()
}

/// Whose webhooks are whose, as the daemon answers [`super::sync::Ask::Hooks`].
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Computers {
    /// The names this computer takes webhooks at, now and before.
    #[serde(default)]
    pub own: Vec<String>,
    /// The fleet's other computers; none outside a fleet.
    #[serde(default)]
    pub others: Vec<Computer>,
}

/// Another computer of the fleet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    /// Its member id, hex.
    pub id: String,
    pub name: String,
    /// Its names; absent until it shares them, as an older build never does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosts: Option<Vec<String>>,
    /// Whether it is connected to the fleet now, as far as this one knows.
    #[serde(default)]
    pub connected: bool,
    /// When this computer saw it go, in Unix milliseconds, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline_since_ms: Option<u64>,
}
