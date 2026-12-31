//! Commits and tags waiting for a person's signature
//! (`docs/remote-signing-plan.md`). The helper Git runs ([`helper`]) hands
//! each one over; the paired devices that enrolled a key are told; the first
//! valid signature answers it. A signature proves itself: it is checked
//! against the device's own key and the object asked about, so nothing a
//! device or the network says about it is trusted.

mod audit;
pub mod helper;
mod keys;

pub(crate) use keys::Error;

use crate::{
    control::{
        ASK_WAIT, DeviceId,
        signing::{
            Answer, Ask, Decision, MAX_OBJECT, MAX_PROOF, Outcome, PATIENCE, Request, Requests,
            Signer, Submission,
            object::{Kind, Signable},
            sshsig,
        },
    },
    push::{self, Privacy},
    web::State,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use keys::Keys;
use std::{
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, watch};

/// The most requests waiting at once, so a runaway loop cannot bury one.
const MAX_WAITING: usize = 8;
/// How long a request stays after its helper last asked: it asks again the
/// moment each wait returns, so this long means its `git` was killed.
const ABANDONED: Duration = Duration::from_secs(15);
/// Notices kept for a notifier that falls behind.
const NOTICES: usize = 32;

/// What devices that sign are told.
#[derive(Clone, Debug)]
pub(crate) struct Notice {
    pub(crate) devices: Vec<DeviceId>,
    pub(crate) notification: push::Notification,
}

struct Waiting {
    /// What phones read, its `remaining_ms` filled in as they do.
    wire: Request,
    object: Vec<u8>,
    subject: String,
    /// It may go unsigned if nobody answers: a commit, unless the person
    /// wants none without a signature. A tag names a release.
    optional: bool,
    since: Instant,
    heard: Instant,
    answer: Option<Answer>,
}

impl Waiting {
    fn open(&self) -> bool {
        self.answer.is_none()
    }
}

#[derive(Default)]
struct Inner {
    waiting: Vec<Waiting>,
    /// A request expired and no device was seen since: the next commits go
    /// unsigned at once rather than each waiting in turn.
    away: bool,
}

/// The daemon's side of signing.
pub(crate) struct Signing {
    /// `STATE_DIR/signing`, owner only, made when a device enrolls.
    dir: PathBuf,
    inner: Mutex<Inner>,
    answered: Condvar,
    keys: Mutex<Keys>,
    notices: broadcast::Sender<Notice>,
    /// Counts changes to what waits, for phones that are open.
    changes: watch::Sender<u64>,
}

impl Signing {
    pub(crate) fn new(state_dir: &Path) -> Self {
        let dir = state_dir.join("signing");
        Self {
            keys: Mutex::new(Keys::load(&dir)),
            dir,
            inner: Mutex::default(),
            answered: Condvar::new(),
            notices: broadcast::channel(NOTICES).0,
            changes: watch::channel(0).0,
        }
    }

    pub(crate) fn notices(&self) -> broadcast::Receiver<Notice> {
        self.notices.subscribe()
    }

    pub(crate) fn watch(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keys(&self) -> MutexGuard<'_, Keys> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(all(test, unix))]
impl Signing {
    /// Request `id`, as if it had waited `by` already.
    pub(crate) fn age(&self, id: &str, by: Duration) {
        for one in &mut self.inner().waiting {
            if one.wire.id == id
                && let Some(earlier) = one.since.checked_sub(by)
            {
                one.since = earlier;
            }
        }
    }

    pub(crate) fn set_away(&self) {
        self.inner().away = true;
    }

    pub(crate) fn knows(&self, device: &DeviceId) -> bool {
        self.keys().get(device).is_some()
    }
}

/// The devices that sign here, each still paired. Forgets the others' keys.
fn signers(state: &State) -> Vec<(DeviceId, String)> {
    let paired: Vec<(DeviceId, String)> = state
        .auth()
        .devices()
        .list(|_| false)
        .into_iter()
        .map(|device| (device.id, device.name))
        .collect();
    let mut keys = state.signing.keys();
    if let Err(error) = keys.retain(|device| paired.iter().any(|(id, _)| id == device)) {
        tracing::warn!(%error, "could not forget an unpaired device's signing key");
    }
    paired
        .into_iter()
        .filter(|(id, _)| keys.get(id).is_some())
        .collect()
}

/// Answers the helper. Blocks for [`ASK_WAIT`] at most.
pub(crate) fn answer(state: &State, ask: Ask) -> Answer {
    match ask {
        Ask::Submit(submission) => submit(state, *submission),
        Ask::Wait { id } => wait(state, &id),
        Ask::Withdraw { id } => {
            withdraw(state, |one| one.wire.id == id);
            Answer::Unknown
        }
        Ask::Status => Answer::Status {
            devices: devices(state),
        },
    }
}

/// The devices that sign here, with the key of each.
pub(crate) fn devices(state: &State) -> Vec<Signer> {
    let signers = signers(state);
    let keys = state.signing.keys();
    signers
        .into_iter()
        .filter_map(|(id, name)| {
            let key = sshsig::public_key(keys.get(&id)?);
            Some(Signer { name, key })
        })
        .collect()
}

fn submit(state: &State, submission: Submission) -> Answer {
    let signers = signers(state);
    if signers.is_empty() || state.demo {
        return Answer::Off;
    }
    let Ok(object) = STANDARD.decode(&submission.object) else {
        return Answer::Refused;
    };
    if object.len() > MAX_OBJECT {
        return Answer::Refused;
    }
    let Some(signable) = Signable::parse(&object) else {
        return Answer::Refused;
    };
    let optional = matches!(signable.kind, Kind::Commit { .. }) && !submission.required;
    let subject = signable.subject.to_owned();
    prune(state);
    let size: usize = submission.proof.iter().map(|one| one.data.len()).sum();
    let layout = state.hub.layout();
    let chat = submission.chat.as_deref().and_then(|chat| {
        layout
            .workspaces
            .iter()
            .flat_map(|workspace| &workspace.chats)
            .find(|row| row.endpoint.as_str() == chat)
    });
    let now = Instant::now();
    let wire = Request {
        id: uuid::Uuid::new_v4().simple().to_string(),
        object: submission.object,
        computer: state.computer.clone(),
        folder: submission.folder,
        repository: submission.repository,
        branch: submission.branch,
        chat: chat.map(|row| row.title.clone()),
        pane: chat.map(|row| row.pane.clone()),
        remaining_ms: 0,
        required: submission.required,
        // Base64 is a third longer than what it holds.
        proof: if size <= MAX_PROOF / 3 * 4 + 4096 {
            submission.proof
        } else {
            Vec::new()
        },
    };
    let id = wire.id.clone();
    let place = [wire.repository.as_deref(), wire.branch.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    {
        let mut inner = state.signing.inner();
        if inner.away && optional {
            drop(inner);
            record(state, "unsigned", None, &id, &subject);
            return Answer::Expired;
        }
        if inner.waiting.iter().filter(|one| one.open()).count() >= MAX_WAITING {
            return Answer::Busy;
        }
        inner.waiting.push(Waiting {
            wire,
            object,
            subject: subject.clone(),
            optional,
            since: now,
            heard: now,
            answer: None,
        });
    }
    let shown = state.privacy == Privacy::Excerpt;
    tell(
        state,
        signers.into_iter().map(|(id, _)| id).collect(),
        push::Notification::signature(
            &id,
            &state.computer,
            shown.then_some(subject.as_str()),
            if shown { &place } else { "" },
        ),
    );
    Answer::Pending { id }
}

fn wait(state: &State, id: &str) -> Answer {
    // The helper asks every few seconds, so this also sees a device that
    // was unpaired while it waited.
    release_unless_signed(state);
    let signing = &state.signing;
    let until = Instant::now() + ASK_WAIT;
    let mut inner = signing.inner();
    loop {
        let now = Instant::now();
        let Some(index) = inner.waiting.iter().position(|one| one.wire.id == id) else {
            return Answer::Unknown;
        };
        let one = &mut inner.waiting[index];
        one.heard = now;
        if one.answer.is_some() {
            let one = inner.waiting.remove(index);
            return one.answer.unwrap_or(Answer::Unknown);
        }
        if now.duration_since(one.since) >= PATIENCE {
            let one = inner.waiting.remove(index);
            inner.away |= one.optional;
            drop(inner);
            let action = if one.optional { "unsigned" } else { "expired" };
            record(state, action, None, id, &one.subject);
            clear(state, id);
            return Answer::Expired;
        }
        let Some(left) = until
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
        else {
            return Answer::Pending { id: id.to_owned() };
        };
        inner = signing
            .answered
            .wait_timeout(inner, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

/// With no device left to sign, what waits is signed as Git normally would:
/// nobody could answer it.
fn release_unless_signed(state: &State) {
    if !signers(state).is_empty() {
        return;
    }
    let mut released = Vec::new();
    for one in &mut state.signing.inner().waiting {
        if one.open() {
            one.answer = Some(Answer::Off);
            released.push((one.wire.id.clone(), one.subject.clone()));
        }
    }
    if released.is_empty() {
        return;
    }
    state.signing.answered.notify_all();
    for (id, subject) in released {
        record(state, "released", None, &id, &subject);
        clear(state, &id);
    }
}

/// Drops the requests whose helper stopped asking.
fn prune(state: &State) {
    let now = Instant::now();
    withdraw(state, |one| now.duration_since(one.heard) >= ABANDONED);
}

fn withdraw(state: &State, gone: impl Fn(&Waiting) -> bool) {
    let mut withdrawn = Vec::new();
    state.signing.inner().waiting.retain(|one| {
        let gone = gone(one);
        if gone && one.open() {
            withdrawn.push(one.wire.id.clone());
        }
        !gone
    });
    for id in withdrawn {
        clear(state, &id);
    }
}

/// The requests waiting for `device`, by id. Its socket asking says nothing
/// of a person being there.
pub(crate) fn waiting(state: &State, device: &DeviceId) -> Vec<String> {
    if state.signing.keys().get(device).is_none() {
        return Vec::new();
    }
    let now = Instant::now();
    let inner = state.signing.inner();
    let open = inner.waiting.iter().filter(|one| one.open());
    open.filter(|one| now.duration_since(one.heard) < ABANDONED)
        .map(|one| one.wire.id.clone())
        .collect()
}

/// What waits for `device`, which shows someone is there.
pub(crate) fn pending(state: &State, device: &DeviceId) -> Requests {
    prune(state);
    let key = state
        .signing
        .keys()
        .get(device)
        .map(|key| URL_SAFE_NO_PAD.encode(key.to_sec1_point(false).as_bytes()));
    // A device that cannot sign is shown nothing to sign.
    if key.is_none() {
        return Requests::default();
    }
    let now = Instant::now();
    let mut inner = state.signing.inner();
    inner.away = false;
    let requests = inner
        .waiting
        .iter()
        .filter(|one| one.open())
        .map(|one| {
            let left = PATIENCE.saturating_sub(now.duration_since(one.since));
            Request {
                remaining_ms: u64::try_from(left.as_millis()).unwrap_or(u64::MAX),
                ..one.wire.clone()
            }
        })
        .collect();
    Requests { key, requests }
}

/// Takes `device`'s answer to request `id`. The first valid one stands.
pub(crate) fn decide(state: &State, device: &DeviceId, id: &str, decision: &Decision) -> Outcome {
    let Some(key) = state.signing.keys().get(device).copied() else {
        return Outcome::Unverified;
    };
    let mut inner = state.signing.inner();
    inner.away = false;
    let Some(one) = inner
        .waiting
        .iter_mut()
        .find(|one| one.wire.id == id && one.open())
    else {
        return Outcome::Gone;
    };
    let (answer, outcome) = match decision {
        Decision::Deny => (Answer::Denied, Outcome::Denied),
        Decision::Sign { signature } => {
            let signature = URL_SAFE_NO_PAD
                .decode(signature)
                .ok()
                .and_then(|raw| sshsig::armored(&key, &one.object, &raw));
            let Some(signature) = signature else {
                drop(inner);
                record(state, "unverified", Some(device), id, "");
                return Outcome::Unverified;
            };
            (Answer::Signed { signature }, Outcome::Signed)
        }
    };
    one.answer = Some(answer);
    let subject = one.subject.clone();
    drop(inner);
    state.signing.answered.notify_all();
    let action = match outcome {
        Outcome::Signed => "signed",
        _ => "denied",
    };
    record(state, action, Some(device), id, &subject);
    clear(state, id);
    outcome
}

/// This computer's copy of the key its agents sign with.
pub(crate) fn store(
    state: &State,
) -> crate::control::commit_key::Store<crate::control::commit_key::System> {
    let dir = state.signing.dir.clone();
    crate::control::commit_key::Store::new(dir, crate::control::commit_key::System::Agents)
}

/// Keeps `key`, a SEC1 point in base64url, as `device`'s.
pub(crate) fn enroll(state: &State, device: &DeviceId, key: &str) -> Result<bool, Error> {
    let Some(key) = keys::point(key) else {
        return Ok(false);
    };
    state.signing.keys().set(device, &key)?;
    record(state, "enrolled", Some(device), "", "");
    Ok(true)
}

/// Forgets `device`'s key: it signs nothing more here.
pub(crate) fn forget(state: &State, device: &DeviceId) -> Result<(), Error> {
    state.signing.keys().retain(|one| one != device)?;
    record(state, "forgotten", Some(device), "", "");
    release_unless_signed(state);
    Ok(())
}

fn tell(state: &State, devices: Vec<DeviceId>, notification: push::Notification) {
    state.signing.changes.send_modify(|count| *count += 1);
    // No receiver: this daemon sends no pushes, and a phone that is open
    // reads the request by asking.
    let _ = state.signing.notices.send(Notice {
        devices,
        notification,
    });
}

fn clear(state: &State, id: &str) {
    let devices = signers(state).into_iter().map(|(id, _)| id).collect();
    tell(state, devices, push::Notification::signature_cleared(id));
}

fn record(state: &State, action: &str, device: Option<&DeviceId>, request: &str, subject: &str) {
    audit::append(
        &state.signing.dir,
        &audit::Event {
            time: crate::web::now_ms() / 1000,
            action,
            device: device.map(|device| device.0.as_str()),
            request,
            subject,
        },
    );
}
