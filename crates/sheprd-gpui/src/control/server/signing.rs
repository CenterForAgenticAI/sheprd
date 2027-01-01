//! `signing`: reads what `commit_keys` knows, makes the first key, or opens
//! its Settings page. Copying, replacing, and removing it stay with the
//! person.
use super::{Watches, in_window, socket, window_for};
use crate::{
    SheprdWindow,
    commit_keys::{CommitKeys, NotFirst, State},
    control::protocol::{
        Call, Caller, ErrorCode, Response,
        signing::{Approval, Reply, SigningOp},
    },
};
use gpui::{App, Context};
use sheprd_remote_control::control::signing::sshsig;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// Less than the caller waits. A TPM takes a second or two.
const WAIT: Duration = Duration::from_secs(8);

pub(super) fn serve(
    call: Call<SigningOp>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Call { caller, op } = call;
    if op == SigningOp::Open {
        return incoming.respond(open(&caller, cx));
    }
    if let Err(response) = window_for(&caller, cx) {
        return incoming.respond(response);
    }
    if !CommitKeys::managed(cx) {
        return incoming.respond(Response::error(
            ErrorCode::Unsupported,
            "Another Sheprd on this computer manages the signing key",
        ));
    }
    if op == SigningOp::Status {
        return incoming.respond(Response::Signing {
            reply: Reply {
                fingerprint: CommitKeys::public(cx).and_then(|key| sshsig::fingerprint(&key)),
                devices: CommitKeys::devices(cx),
                public: CommitKeys::public(cx),
                computers: CommitKeys::computers(cx),
                approval: CommitKeys::approval(cx),
            },
        });
    }
    // An outside program has no person's word for it.
    if caller.via.is_some() {
        return incoming.respond(Response::error(
            ErrorCode::Unsupported,
            "Only the person, or an agent in Sheprd, can make the signing key",
        ));
    }
    let started = create(caller, cx);
    watches.add(
        incoming,
        WAIT,
        move |cx| match &mut *started.borrow_mut() {
            Started::Checking => None,
            Started::Refused(response) => response.take(),
            Started::Making => made(cx),
        },
        Response::error(
            ErrorCode::Timeout,
            "Still making or copying the key; `sheprd signing status` says once this computer has it",
        ),
        cx,
    );
}

pub(super) fn open(caller: &Caller, cx: &mut App) -> Response {
    in_window(caller, cx, |_, _, cx| {
        let view = cx.entity().downgrade();
        crate::settings_window::open_commit_signing(view, cx);
        Response::done("Opening Commit signing in Settings.")
    })
}

/// For a program on another host. A key goes to every computer of the fleet,
/// which one host has no say in, so the person makes or copies it.
pub(super) fn open_from_host(cx: &mut Context<SheprdWindow>) -> Response {
    let view = cx.entity().downgrade();
    crate::settings_window::open_commit_signing(view, cx);
    let next = if !CommitKeys::managed(cx) {
        "It says which Sheprd manages the signing key."
    } else if CommitKeys::approval(cx) == Approval::Phone {
        "The person's phone signs commits, so no computer has a key; the page says which \
         computers a phone signs for."
    } else if CommitKeys::public(cx).is_some() {
        "There is a signing key; the person can copy it to a computer that does not have it there."
    } else {
        "No key was made: the person makes it there with Create key, then adds it to GitHub."
    };
    Response::done(format!(
        "Opened Settings > Commit signing in Sheprd on the person's computer. {next}"
    ))
}

/// How far making the first key is.
enum Started {
    /// Whether there is one is being read.
    Checking,
    Refused(Option<Response>),
    Making,
}

/// Makes the first key, with the page open for the person to see it and to
/// add it to GitHub.
fn create(caller: Caller, cx: &mut App) -> Rc<RefCell<Started>> {
    let started = Rc::new(RefCell::new(Started::Checking));
    let task = CommitKeys::create_first(cx);
    let slot = started.clone();
    cx.spawn(async move |cx| {
        let now = match task.await {
            Ok(()) => {
                cx.update(|cx| open(&caller, cx));
                Started::Making
            }
            Err(why) => Started::Refused(Some(refusal(why))),
        };
        slot.replace(now);
    })
    .detach();
    started
}

fn refusal(why: NotFirst) -> Response {
    match why {
        NotFirst::Exists => Response::done(
            "Agents already have a signing key, so none was made. `sheprd signing status` shows \
             which computers have it; the person copies or replaces it in Settings > Commit signing.",
        ),
        NotFirst::Phone => Response::error(
            ErrorCode::Failed,
            "The person signs commits on their phone, so no key was made; only they can change \
             that, in Settings > Commit signing",
        ),
        NotFirst::Busy => Response::error(
            ErrorCode::Busy,
            "Sheprd is reading or changing the signing key; try again in a moment",
        ),
        NotFirst::Unread => Response::error(
            ErrorCode::Failed,
            "Sheprd cannot read whether there is a signing key; the person can make a new one in \
             Settings > Commit signing",
        ),
    }
}

/// The answer once the key is made and this computer has it or cannot, so a
/// chat started next signs, or the caller knows that it does not.
fn made(cx: &mut App) -> Option<Response> {
    if CommitKeys::busy(cx).is_some() {
        return None;
    }
    if CommitKeys::public(cx).is_some() {
        let here = match CommitKeys::here(cx)? {
            State::Holds => "Chats started on this computer from now on sign with it.",
            _ => "This computer does not have it, so chats here do not sign with it.",
        };
        return Some(Response::done(format!(
            "Made a signing key for agents and opened Settings > Commit signing. The person must add it \
             to GitHub there, as a Signing Key; until then its commits show as Unverified. {here} \
             `sheprd signing status` says which computers have the key; a chat on another signs \
             only if it was started once that one had it."
        )));
    }
    let why = CommitKeys::error(cx).unwrap_or_default();
    Some(Response::error(
        ErrorCode::Failed,
        format!("Could not make a signing key: {why}"),
    ))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
