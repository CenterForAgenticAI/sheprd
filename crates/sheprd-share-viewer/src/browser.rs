use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use sheprd_chat_protocol::{
    Cursor, EntryId, Transcript,
    sharing::{
        MAX_RESPONSE_BYTES, Read, Update, VERSION,
        admission::{self, Envelope, MAX_LINK_BYTES, VIEWER_PATH},
        snapshot::{
            MAX_STATIC_SNAPSHOT_BYTES, STATIC_FRAGMENT_PREFIX, SnapshotError, StaticSnapshot,
        },
    },
};
use sheprd_relay::{
    Endpoint, RouteId,
    socket::{self, Hello, ToPeer},
};
use sheprd_tunnel::{Identity, Initiator, Keys, Transport, frame, record::Opened, sealed};
use wasm_bindgen::prelude::*;
use web_time::Instant;

type Result<T> = std::result::Result<T, JsError>;

fn invalid(_: impl std::fmt::Debug) -> JsError {
    JsError::new("invalid")
}

fn signature(key: &SigningKey, bytes: &[u8]) -> [u8; 64] {
    let signed: Signature = key.sign(bytes);
    signed.to_bytes().into()
}

/// A short link's fragment is only a sealed invitation's secret.
fn secret(fragment: &str) -> Option<[u8; sealed::SECRET_LEN]> {
    let mut secret = [0; sealed::SECRET_LEN];
    (B64.decode_slice(fragment, &mut secret).ok() == Some(secret.len())).then_some(secret)
}

/// A static snapshot link's fragment is `s.` followed by the 32-byte secret.
fn static_secret(fragment: &str) -> Option<[u8; sealed::SECRET_LEN]> {
    fragment
        .strip_prefix(STATIC_FRAGMENT_PREFIX)
        .and_then(secret)
}

/// The id to fetch a short link's sealed invitation by, from the relay's
/// `/v1/invitation/{id}`, or nothing for a long link. The secret itself
/// never leaves this worker.
#[wasm_bindgen(js_name = invitationId)]
pub fn invitation_id(fragment: &str) -> Option<String> {
    secret(fragment).map(|secret| B64.encode(sealed::id(&secret)))
}

/// The id to fetch a static snapshot by, from the relay's `/v1/snapshot/{id}`,
/// or nothing when `fragment` is not a static snapshot link. The secret never
/// leaves this worker.
#[wasm_bindgen(js_name = staticId)]
pub fn static_id(fragment: &str) -> Option<String> {
    static_secret(fragment).map(|secret| B64.encode(sealed::id(&secret)))
}

/// Opens and validates an encrypted static snapshot against `landing` and the
/// secret in `fragment`. Returns the validated snapshot JSON for the viewer.
#[wasm_bindgen(js_name = openStatic)]
pub fn open_static(landing: &str, fragment: &str, sealed_bytes: &[u8]) -> Result<String> {
    if landing.len() + fragment.len() + 1 > MAX_LINK_BYTES
        || sealed_bytes.is_empty()
        || sealed_bytes.len() > MAX_STATIC_SNAPSHOT_BYTES
    {
        return Err(invalid(()));
    }
    let base = landing
        .strip_suffix(VIEWER_PATH)
        .ok_or_else(|| invalid(()))?;
    let relay = Endpoint::parse(base).map_err(invalid)?;
    if !relay.is_secure() || relay.to_string() != base {
        return Err(invalid(()));
    }
    let secret = static_secret(fragment).ok_or_else(|| invalid(()))?;
    let json = sealed::open(&secret, sealed_bytes).map_err(invalid)?;
    let snapshot: StaticSnapshot = serde_json::from_slice(&json).map_err(invalid)?;
    snapshot.validate(base).map_err(|err| match err {
        SnapshotError::Version => JsError::new("version"),
        SnapshotError::Invalid => invalid(()),
    })?;
    serde_json::to_string(&snapshot).map_err(invalid)
}

#[wasm_bindgen]
pub struct Guest {
    envelope: Envelope,
    relay: Endpoint,
    route: RouteId,
    host: Identity,
    keys: Keys,
    viewer: SigningKey,
    bootstrap: SigningKey,
    capability: [u8; 32],
    handshake: Option<Initiator>,
    transport: Option<Transport>,
    cursor: Option<Cursor>,
    transcript: Transcript,
    /// The oldest entry this epoch has shown, where the next page ends.
    oldest: Option<EntryId>,
    /// The last page received, as JSON, until the worker takes it.
    page: Option<String>,
}

#[wasm_bindgen]
impl Guest {
    /// `sealed` is what the relay holds for a short link's fragment.
    #[wasm_bindgen(constructor)]
    pub fn new(landing: &str, fragment: &str, sealed: Option<Vec<u8>>) -> Result<Guest> {
        if landing.len() + fragment.len() + 1 > MAX_LINK_BYTES {
            return Err(invalid(()));
        }
        let base = landing
            .strip_suffix(VIEWER_PATH)
            .ok_or_else(|| invalid(()))?;
        let relay = Endpoint::parse(base).map_err(invalid)?;
        let json = match (secret(fragment), sealed) {
            (Some(secret), Some(sealed)) => sealed::open(&secret, &sealed).map_err(invalid)?,
            (Some(_), None) => return Err(invalid(())),
            (None, _) => B64
                .decode(admission::join_fragment(fragment))
                .map_err(invalid)?,
        };
        let env: Envelope = serde_json::from_slice(&json).map_err(invalid)?;
        if !relay.is_secure()
            || relay.to_string() != base
            || env.relay != base
            || env.share.0.is_nil()
            || env.grant.0.is_nil()
        {
            return Err(invalid(()));
        }
        if env.version != VERSION {
            return Err(JsError::new("version"));
        }
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).map_err(invalid)?;
        Ok(Self {
            relay,
            route: RouteId::parse(&env.route).ok_or_else(|| invalid(()))?,
            host: Identity::from_bytes(&B64.decode(&env.identity).map_err(invalid)?)
                .map_err(invalid)?,
            bootstrap: SigningKey::from_slice(&B64.decode(&env.bootstrap).map_err(invalid)?)
                .map_err(invalid)?,
            capability: B64
                .decode(&env.capability)
                .map_err(invalid)?
                .try_into()
                .map_err(invalid)?,
            keys: Keys::generate().map_err(invalid)?,
            viewer: SigningKey::from_slice(&seed).map_err(invalid)?,
            envelope: env,
            handshake: None,
            transport: None,
            cursor: None,
            transcript: Transcript::default(),
            oldest: None,
            page: None,
        })
    }

    pub fn expiry(&self) -> u64 {
        self.envelope.expires_ms
    }

    pub fn url(&self) -> String {
        self.relay.dial(&self.route).to_string()
    }

    pub fn hello(&self, challenge: &str, enrollment: bool) -> Result<String> {
        let ToPeer::Challenge { nonce, version } =
            serde_json::from_str(challenge).map_err(invalid)?
        else {
            return Err(invalid(()));
        };
        if version != sheprd_relay::endpoint::PROTOCOL {
            return Err(JsError::new("version"));
        }
        let nonce = B64
            .decode(nonce)
            .map_err(invalid)?
            .try_into()
            .map_err(invalid)?;
        let key = if enrollment {
            &self.bootstrap
        } else {
            &self.viewer
        };
        let bytes = socket::dial_signed(&self.relay.proof_name(), &nonce, &self.route);
        serde_json::to_string(&Hello {
            key: B64.encode(key.verifying_key().to_sec1_point(true).as_bytes()),
            signature: B64.encode(signature(key, &bytes)),
            token: None,
        })
        .map_err(invalid)
    }

    pub fn begin(&mut self) -> Result<Vec<u8>> {
        self.transport = None;
        let (handshake, first) =
            Initiator::session(&self.keys, &self.host, self.route.as_bytes()).map_err(invalid)?;
        self.handshake = Some(handshake);
        frame::encode(&first).map_err(invalid)
    }

    pub fn admit(&mut self, answer: &[u8], enrollment: bool) -> Result<Vec<u8>> {
        let (transport, hash) = self
            .handshake
            .take()
            .ok_or_else(|| invalid(()))?
            .finish(answer)
            .map_err(invalid)?;
        self.transport = Some(transport);
        let env = &self.envelope;
        let sign = |msg: &[u8]| signature(&self.viewer, msg);
        let body = if enrollment {
            admission::join(
                env.share,
                env.grant,
                &self.capability,
                self.viewer.verifying_key().to_sec1_point(true).as_bytes(),
                sign,
                &hash,
            )
        } else {
            admission::resume(env.share, env.grant, sign, &hash)
        }
        .map_err(invalid)?;
        self.request(&body)
    }

    pub fn read(&mut self) -> Result<Vec<u8>> {
        self.request(
            &serde_json::to_vec(&Read {
                version: VERSION,
                cursor: self.cursor,
                before: None,
            })
            .map_err(invalid)?,
        )
    }

    /// A request for the entries before the oldest one shown, or nothing
    /// before the first view or when it holds no entries.
    pub fn older(&mut self) -> Result<Option<Vec<u8>>> {
        let (Some(cursor), Some(before)) = (self.cursor, self.oldest) else {
            return Ok(None);
        };
        let body = serde_json::to_vec(&Read {
            version: VERSION,
            cursor: Some(cursor),
            before: Some(before),
        })
        .map_err(invalid)?;
        self.request(&body).map(Some)
    }

    /// The epoch of the IDs shown. A new one replaces every entry shown.
    pub fn epoch(&self) -> Option<String> {
        self.cursor.map(|cursor| cursor.epoch.to_string())
    }

    /// `{"entries":[...],"more":bool}` for the last page received, once.
    pub fn take_page(&mut self) -> Option<String> {
        self.page.take()
    }

    pub fn open(&mut self, bytes: &[u8]) -> Result<Vec<u8>> {
        match self
            .transport
            .as_mut()
            .ok_or_else(|| invalid(()))?
            .open(bytes)
            .map_err(invalid)?
        {
            Opened::Data(data) => Ok(data),
            Opened::Closed => Err(JsError::new("closed")),
        }
    }

    pub fn update(&mut self, bytes: &[u8]) -> Result<Option<String>> {
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(invalid(()));
        }
        let update = serde_json::from_slice(bytes).map_err(invalid)?;
        if let Update::Snapshot { cursor, .. } | Update::Changes { cursor, .. } = &update
            && self.cursor.is_none_or(|old| old.epoch != cursor.epoch)
        {
            self.oldest = None;
        }
        self.cursor = Some(match update {
            Update::Page {
                cursor,
                entries,
                more,
            } => {
                // A host only pages the view this guest already holds.
                if self.cursor != Some(cursor)
                    || entries.windows(2).any(|pair| pair[0].id >= pair[1].id)
                    || self
                        .oldest
                        .zip(entries.last())
                        .is_some_and(|(oldest, last)| last.id >= oldest)
                {
                    return Err(invalid(()));
                }
                if let Some(first) = entries.first() {
                    self.oldest = Some(first.id);
                }
                let json = serde_json::to_string(&serde_json::json!({
                    "entries": entries,
                    "more": more,
                }))
                .map_err(invalid)?;
                self.page = Some(json);
                return Ok(None);
            }
            Update::Snapshot { cursor, transcript } => {
                self.transcript = *transcript;
                cursor
            }
            Update::Changes { cursor, changes } => {
                for change in changes {
                    self.transcript.apply(&change).map_err(invalid)?;
                }
                cursor
            }
            Update::Unchanged { .. } => return Ok(None),
        });
        if let Some(first) = self.transcript.entries.first() {
            self.oldest = Some(self.oldest.map_or(first.id, |oldest| oldest.min(first.id)));
        }
        let json = serde_json::to_string(&self.transcript).map_err(invalid)?;
        if json.len() > MAX_RESPONSE_BYTES {
            return Err(invalid(()));
        }
        Ok(Some(json))
    }
}

impl Guest {
    fn request(&mut self, body: &[u8]) -> Result<Vec<u8>> {
        let len = u32::try_from(body.len()).map_err(invalid)?;
        let plain = [&len.to_be_bytes()[..], body].concat();
        let record = self
            .transport
            .as_mut()
            .ok_or_else(|| invalid(()))?
            .seal(&plain, Instant::now())
            .map_err(invalid)?;
        frame::encode(&record).map_err(invalid)
    }
}
