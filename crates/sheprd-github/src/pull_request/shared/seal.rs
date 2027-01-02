//! Bind a read to the exact server, credential, request shape and start
//! time. No credential, unkeyed token digest, repo name or query on the wire.
use super::wire::{Id, Sealed};
use crate::ServerToken;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305,
    aead::{Aead as _, Payload},
};
use hkdf::Hkdf;
use secrecy::ExposeSecret as _;
use serde::{Serialize, de::DeserializeOwned};
use sha2::Sha256;
use zeroize::Zeroizing;

pub(super) struct Keys {
    derive: Hkdf<Sha256>,
    pub account: Id,
    cipher: XChaCha20Poly1305,
}

impl Keys {
    pub fn new(token: &ServerToken) -> Option<Self> {
        let secret = token.token.expose_secret();
        if secret.is_empty() {
            return None;
        }
        let root = Hkdf::<Sha256>::new(Some(b"sheprd.github.read.v1"), secret.as_bytes());
        let mut key = Zeroizing::new([0; 32]);
        root.expand(token.server.host().as_bytes(), &mut *key)
            .ok()?;
        let derive = Hkdf::<Sha256>::from_prk(key.as_slice()).ok()?;
        let mut account = [0; 32];
        derive.expand(b"budget", &mut account).ok()?;
        derive.expand(b"payload", &mut *key).ok()?;
        Some(Self {
            derive,
            account,
            cipher: XChaCha20Poly1305::new((&*key).into()),
        })
    }

    pub fn id(&self, lookup: impl Serialize) -> Option<Id> {
        let mut id = [0; 32];
        self.derive
            .expand(&serde_json::to_vec(&lookup).ok()?, &mut id)
            .ok()?;
        Some(id)
    }

    pub fn seal(&self, id: &Id, at: i64, value: &impl Serialize) -> Option<Sealed> {
        let plain = serde_json::to_vec(value).ok()?;
        if plain.len() > 750_000 {
            return None;
        }
        let mut nonce = [0; 24];
        getrandom::fill(&mut nonce).ok()?;
        let aad = [id.as_slice(), &at.to_be_bytes()].concat();
        let encrypted = self
            .cipher
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: &plain,
                    aad: &aad,
                },
            )
            .ok()?;
        Some(Sealed {
            at,
            data: STANDARD.encode([nonce.as_slice(), &encrypted].concat()),
        })
    }

    pub fn open<T: DeserializeOwned>(&self, id: &Id, sealed: &Sealed) -> Option<T> {
        if sealed.data.len() > 1_048_576 {
            return None;
        }
        let data = STANDARD.decode(&sealed.data).ok()?;
        let (nonce, msg) = data.split_first_chunk::<24>()?;
        let aad = [id.as_slice(), &sealed.at.to_be_bytes()].concat();
        let plain = self
            .cipher
            .decrypt(nonce.into(), Payload { msg, aad: &aad })
            .ok()?;
        serde_json::from_slice(&plain).ok()
    }
}
