//! What becomes of one delivery: which hook its token names, whether GitHub
//! signed it, whether the trigger takes it, and whether it was seen before.
//! Every refusal is an answer, never an error, and says no more than its
//! status.

use super::{
    admission::{Admission, Slot},
    nudges,
};
use crate::store::{
    Store,
    hooks::{DeliveryRow, HookRow},
};
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;
use sheprd_automation::{
    HookValues, Webhook,
    report::DeliveryAbout,
    webhook::{Verify, about, as_text, delivery_data, event_time, lookup},
};
use sheprd_remote_control::hooks::Delivery;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, PoisonError, RwLock},
};

/// Deliveries one hook takes a minute; GitHub sends far fewer.
const PER_HOOK_PER_MINUTE: u32 = 60;
/// Deliveries a repository's own hook takes a minute: each costs a lookup
/// and starts nothing, and one push of a large CI sends more than 60.
const PER_REPOSITORY_PER_MINUTE: u32 = 300;
/// `X-GitHub-Delivery` ids remembered, so a redelivery runs nothing twice.
const SEEN: usize = 1024;

/// One active `on_webhook` trigger.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    /// The fingerprint its script was approved with.
    pub approved: String,
    pub trigger: usize,
    pub name: String,
    pub secret: String,
    pub webhook: Webhook,
}

/// A delivery a trigger takes, for the daemon to start a run on.
#[derive(Clone, Debug, PartialEq)]
pub struct Fired {
    pub path: String,
    /// The fingerprint of the script whose trigger took it: another version
    /// may have other conditions, so it never runs this delivery.
    pub approved: String,
    pub trigger: usize,
    pub hook: HookValues,
    /// What the log and the run keep of it.
    pub about: DeliveryAbout,
    /// Its place among those the daemon holds.
    pub slot: Slot,
}

/// The active hooks by token, which the daemon replaces as scripts are
/// approved, paused and edited; `None` until it first did.
#[derive(Debug, Default)]
pub struct Registry(RwLock<Option<HashMap<String, Arc<Entry>>>>);

impl Registry {
    pub fn replace(&self, entries: HashMap<String, Arc<Entry>>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Some(entries);
    }

    /// The active triggers' tokens; `None` before the daemon read the scripts.
    pub fn tokens(&self) -> Option<HashSet<String>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|entries| entries.keys().cloned().collect())
    }

    /// Whether any active trigger takes only GitHub's addresses.
    pub fn wants_github_ranges(&self) -> bool {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flat_map(HashMap::values)
            .any(|entry| entry.webhook.from_github)
    }

    /// The active trigger `row` belongs to, with the secret `row` has now.
    fn of(&self, row: &HookRow) -> Option<Arc<Entry>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flat_map(HashMap::values)
            .find(|entry| entry.path == row.path && entry.name == row.name)
            .map(|entry| {
                Arc::new(Entry {
                    secret: row.secret.clone(),
                    ..Entry::clone(entry)
                })
            })
    }

    fn get(&self, token: &str) -> Option<Arc<Entry>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()?
            .get(token)
            .cloned()
    }
}

/// Whose hook a token is.
enum Found {
    Nothing,
    Trigger(Arc<Entry>),
    Repository(Box<HookRow>),
}

/// A delivery answered without a run: the status, why, as the log keeps it,
/// and what it was about once it was known to be the sender's.
struct Refusal {
    status: u16,
    why: &'static str,
    about: DeliveryAbout,
}

impl Refusal {
    fn about(status: u16, why: &'static str, about: DeliveryAbout) -> Self {
        Self { status, why, about }
    }
}

impl From<(u16, &'static str)> for Refusal {
    fn from((status, why): (u16, &'static str)) -> Self {
        Self::about(status, why, DeliveryAbout::default())
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Answered as is: 200 for one taken and let go, else a refusal.
    Answer(u16),
    /// Taken: 202 once the daemon has it.
    Fire(Box<Fired>),
}

/// What the log keeps of a delivery that fired, taken before it goes to
/// the daemon.
pub struct Sent {
    path: String,
    name: String,
    row: DeliveryRow,
}

impl Sent {
    pub fn of(fired: &Fired, size: usize) -> Self {
        Self {
            path: fired.path.clone(),
            name: fired.hook.name.clone(),
            row: DeliveryRow {
                about: fired.about.clone(),
                delivery: fired.hook.delivery.chars().take(64).collect(),
                event: fired.hook.event.chars().take(64).collect(),
                size: size as u64,
                received_at: i64::try_from(fired.hook.received_at).unwrap_or_default(),
                status: 0,
                outcome: String::new(),
            },
        }
    }
}

/// A hook's script and name, and a delivery's id.
type Seen = (String, String, String);

/// The listener's state across deliveries.
pub struct Gate {
    registry: Arc<Registry>,
    /// Where deliveries are logged, and checked against for redelivery;
    /// `None` keeps only the in-memory check.
    store: Option<Store>,
    admission: Admission,
    /// Where deliveries no script claims go.
    nudges: Arc<nudges::Queue>,
    /// GitHub's addresses, for `from_github`.
    ranges: super::ranges::Shared,
    /// Per token: the minute counted, and deliveries in it.
    windows: HashMap<String, (u64, u32)>,
    /// Deliveries that ran, each for its hook: senders may give several
    /// hooks the same id.
    seen: HashSet<Seen>,
    seen_order: VecDeque<Seen>,
}

impl Gate {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self {
            registry,
            store: None,
            admission: Admission::default(),
            nudges: Arc::default(),
            ranges: Arc::default(),
            windows: HashMap::new(),
            seen: HashSet::new(),
            seen_order: VecDeque::new(),
        }
    }

    /// Logs deliveries in `store` too, which also remembers those that ran
    /// across restarts.
    pub fn with_store(mut self, store: Store) -> Self {
        self.store = Some(store);
        self
    }

    /// Sends deliveries no script claims to `nudges`.
    pub fn with_nudges(mut self, nudges: Arc<nudges::Queue>) -> Self {
        self.nudges = nudges;
        self
    }

    /// Reads GitHub's addresses from `ranges`, which another thread fills.
    pub fn with_ranges(mut self, ranges: super::ranges::Shared) -> Self {
        self.ranges = ranges;
        self
    }

    /// What becomes of `delivery`. Each one for a known hook is logged but
    /// one that fires, which [`Gate::fired`] logs once the daemon has it.
    pub fn decide(&mut self, delivery: &Delivery, body: &[u8]) -> Outcome {
        let entry = match self.find(&delivery.token) {
            Found::Nothing => return Outcome::Answer(404),
            Found::Trigger(entry) => entry,
            Found::Repository(row) => {
                let refusal = self.judge_repository(&row, delivery, body);
                let status = refusal.status;
                self.record(&row.path, &row.name, delivery, body.len(), refusal);
                return Outcome::Answer(status);
            }
        };
        match self.judge(&entry, delivery, body) {
            Ok(fired) => Outcome::Fire(Box::new(fired)),
            Err(refusal) => {
                let status = refusal.status;
                self.record(&entry.path, &entry.name, delivery, body.len(), refusal);
                Outcome::Answer(status)
            }
        }
    }

    /// Whose hook `token` is. The store says, so a token made, rotated or
    /// forgotten counts at once; the registry says which triggers are active.
    fn find(&self, token: &str) -> Found {
        let row = match self.store.as_ref().map(|store| store.hook_by_token(token)) {
            Some(Ok(None)) => return Found::Nothing,
            Some(Ok(Some(row))) => row,
            // No store to ask: the registry has the tokens of its last sync.
            None | Some(Err(_)) => {
                return self
                    .registry
                    .get(token)
                    .map_or(Found::Nothing, Found::Trigger);
            }
        };
        if row.repository().is_some() {
            return Found::Repository(Box::new(row));
        }
        self.registry
            .of(&row)
            .map_or(Found::Nothing, Found::Trigger)
    }

    /// What becomes of a delivery to a repository's own hook: always
    /// signed, and only ever a nudge.
    fn judge_repository(&mut self, row: &HookRow, delivery: &Delivery, body: &[u8]) -> Refusal {
        // Beside the signature, so its first ping need not wait for them.
        if self.ranges.known() && !self.ranges.is_github(delivery.sender.as_deref()) {
            return (404, "not_github").into();
        }
        if !signed(&row.secret, header(delivery, "x-hub-signature-256"), body) {
            return (401, "unsigned").into();
        }
        if !self.within_rate(
            &delivery.token,
            delivery.received_at,
            PER_REPOSITORY_PER_MINUTE,
        ) {
            return (429, "rate").into();
        }
        let event = header(delivery, "x-github-event");
        if event == Some("ping") {
            return (200, "ping").into();
        }
        let data = delivery_data(decode_body(delivery, body), &[], "");
        let nudges = nudges::of(event, &data, row.repository());
        if nudges.is_empty() {
            return Refusal::about(200, "filtered", about(&data, None));
        }
        self.nudges.push(nudges);
        Refusal::about(202, "nudged", about(&data, None))
    }

    /// Nudges for a signed delivery its trigger lets go.
    fn unclaimed(&self, entry: &Entry, event: Option<&str>, data: &serde_json::Value) {
        if entry.webhook.verify == Verify::Github {
            self.nudges
                .push(nudges::of(event, data, entry.webhook.repo.as_deref()));
        }
    }

    /// Logs what the daemon made of a delivery that fired: 202 once it has
    /// it, 429 when its queue was full, which also lets a redelivery run.
    pub fn fired(&mut self, sent: Sent, status: u16) {
        let taken = status == 202;
        if !taken {
            self.forget(&sent.path, &sent.name, &sent.row.delivery);
        }
        let row = DeliveryRow {
            status,
            outcome: if taken { "fired" } else { "queue_full" }.to_owned(),
            ..sent.row
        };
        if let Some(store) = &self.store {
            let _ = store.record_delivery(&sent.path, &sent.name, &row);
        }
    }

    fn judge(&mut self, entry: &Entry, delivery: &Delivery, body: &[u8]) -> Result<Fired, Refusal> {
        if entry.webhook.from_github && !self.ranges.known() {
            // Nobody can be told from GitHub yet. A signed delivery is asked
            // for again once the addresses are read; an unsigned one learns
            // no more than a wrong token would.
            return Err(if entry.webhook.verify == Verify::Github
                && !signed(&entry.secret, header(delivery, "x-hub-signature-256"), body)
            {
                (404, "not_github")
            } else {
                (503, "no_addresses")
            }
            .into());
        }
        // As unknown as a wrong token, to whoever is not GitHub.
        if entry.webhook.from_github && !self.ranges.is_github(delivery.sender.as_deref()) {
            return Err((404, "not_github").into());
        }
        if entry.webhook.verify == Verify::Github
            && !signed(&entry.secret, header(delivery, "x-hub-signature-256"), body)
        {
            return Err((401, "unsigned").into());
        }
        if !self.within_rate(&delivery.token, delivery.received_at, PER_HOOK_PER_MINUTE) {
            return Err((429, "rate").into());
        }
        let event = header(delivery, "x-github-event");
        if event == Some("ping") {
            return Err((200, "ping").into());
        }
        let data = delivery_data(
            decode_body(delivery, body),
            &delivery.headers,
            delivery.query.as_deref().unwrap_or_default(),
        );
        if let Some(missed) = entry.webhook.misses(event, &data) {
            self.unclaimed(entry, event, &data);
            return Err(Refusal::about(
                200,
                "filtered",
                entry.webhook.about(&data, Some(missed)),
            ));
        }
        if let Some(max_age) = entry.webhook.max_age
            && too_old(&data, delivery.received_at, max_age)
        {
            self.unclaimed(entry, event, &data);
            return Err(Refusal::about(
                200,
                "stale",
                entry.webhook.about(&data, None),
            ));
        }
        let id = header(delivery, "x-github-delivery").unwrap_or_default();
        if !id.is_empty() && (!self.remember(entry, id) || self.ran_before(entry, id)) {
            return Err(Refusal::about(
                200,
                "duplicate",
                entry.webhook.about(&data, None),
            ));
        }
        let window = entry.webhook.coalesce.as_ref().map(|coalesce| {
            let key = lookup(&data, &coalesce.key).and_then(as_text);
            (entry.path.clone(), entry.trigger, key.unwrap_or_default())
        });
        let Some(slot) = self.admission.admit(window) else {
            self.forget(&entry.path, &entry.name, id);
            return Err(Refusal::about(
                429,
                "queue_full",
                entry.webhook.about(&data, None),
            ));
        };
        Ok(Fired {
            slot,
            path: entry.path.clone(),
            approved: entry.approved.clone(),
            trigger: entry.trigger,
            about: entry.webhook.about(&data, None),
            hook: HookValues {
                name: entry.name.clone(),
                event: event.unwrap_or_default().to_owned(),
                delivery: id.to_owned(),
                received_at: delivery.received_at,
                late: self.store.as_ref().is_some_and(|store| {
                    !id.is_empty()
                        && store
                            .delivery_requested(&entry.path, &entry.name, id)
                            .unwrap_or(false)
                }),
                data,
            },
        })
    }

    fn ran_before(&self, entry: &Entry, id: &str) -> bool {
        self.store.as_ref().is_some_and(|store| {
            store
                .delivery_fired(&entry.path, &entry.name, id)
                .unwrap_or(false)
        })
    }

    fn record(&self, path: &str, name: &str, delivery: &Delivery, size: usize, refusal: Refusal) {
        let Some(store) = &self.store else {
            return;
        };
        let row = DeliveryRow {
            delivery: header(delivery, "x-github-delivery")
                .unwrap_or_default()
                .chars()
                .take(64)
                .collect(),
            event: header(delivery, "x-github-event")
                .unwrap_or_default()
                .chars()
                .take(64)
                .collect(),
            size: size as u64,
            received_at: i64::try_from(delivery.received_at).unwrap_or_default(),
            status: refusal.status,
            outcome: refusal.why.to_owned(),
            about: refusal.about,
        };
        let _ = store.record_delivery(path, name, &row);
    }

    /// Forgets a delivery the daemon could not take, so a redelivery may run.
    fn forget(&mut self, path: &str, name: &str, id: &str) {
        let key = seen(path, name, id);
        if self.seen.remove(&key) {
            self.seen_order.retain(|known| *known != key);
        }
    }

    fn within_rate(&mut self, token: &str, now: u64, most: u32) -> bool {
        let minute = now / 60;
        // Only active hooks have windows, so this stays as small as they are.
        self.windows.retain(|_, (at, _)| *at == minute);
        let (_, count) = self.windows.entry(token.to_owned()).or_insert((minute, 0));
        *count += 1;
        *count <= most
    }

    /// Whether `id` is new to `entry`'s hook, remembering it.
    fn remember(&mut self, entry: &Entry, id: &str) -> bool {
        let key = seen(&entry.path, &entry.name, id);
        if !self.seen.insert(key.clone()) {
            return false;
        }
        self.seen_order.push_back(key);
        if self.seen_order.len() > SEEN
            && let Some(oldest) = self.seen_order.pop_front()
        {
            self.seen.remove(&oldest);
        }
        true
    }
}

/// The key of a delivery that ran. Its id is cut as the log cuts it, which is
/// what [`Gate::fired`] has of it.
fn seen(path: &str, name: &str, id: &str) -> Seen {
    (
        path.to_owned(),
        name.to_owned(),
        id.chars().take(64).collect(),
    )
}

/// Whether what `data` reports happened over `max_age` seconds before
/// `received_at`: by the time GitHub put in the body, else by arrival,
/// which is never too old.
fn too_old(data: &serde_json::Value, received_at: u64, max_age: u64) -> bool {
    let Some(at) = event_time(data).and_then(|text| text.parse::<jiff::Timestamp>().ok()) else {
        return false;
    };
    let age = i64::try_from(received_at).unwrap_or(i64::MAX) - at.as_second();
    age > i64::try_from(max_age).unwrap_or(i64::MAX)
}

fn header<'a>(delivery: &'a Delivery, name: &str) -> Option<&'a str> {
    delivery
        .headers
        .iter()
        .rev()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// Whether `signature` is `sha256=` and the HMAC-SHA256 of `body` under
/// `secret`, compared in constant time.
pub fn signed(secret: &str, signature: Option<&str>, body: &[u8]) -> bool {
    let Some(hex) = signature.and_then(|value| value.strip_prefix("sha256=")) else {
        return false;
    };
    let Some(expected) = decode_hex(hex) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() != 64 {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The JSON body, or GitHub's form encoding of it (`payload=…`); `None`
/// when it is neither.
fn decode_body(delivery: &Delivery, body: &[u8]) -> Option<serde_json::Value> {
    // Media types ignore case, as the listener that let this one in does.
    let form = header(delivery, "content-type").is_some_and(|kind| {
        kind.split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case("application/x-www-form-urlencoded")
    });
    if !form {
        return serde_json::from_slice(body).ok();
    }
    let text = std::str::from_utf8(body).ok()?;
    let payload = text
        .split('&')
        .find_map(|pair| pair.strip_prefix("payload="))?;
    serde_json::from_slice(&percent_decode(payload)?).ok()
}

fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = text.get(at + 1..at + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                at += 2;
            }
            other => out.push(other),
        }
        at += 1;
    }
    Some(out)
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
