//! `signing`: reads what `commit_keys` knows, makes the first key, or opens
//! its Settings page. Copying, replacing, and removing it stay with the
//! person.
use super::{Watches, in_window, socket, window_for};
use crate::{
    commit_keys::{CommitKeys, NotFirst},
    control::protocol::{
        Call, Caller, ErrorCode, Response,
        signing::{Reply, SigningOp},
    },
};
use gpui::App;
use std::time::Duration;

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
                public: CommitKeys::public(cx),
                computers: CommitKeys::computers(cx),
            },
        });
    }
    if let Err(response) = create(&caller, cx) {
        return incoming.respond(response);
    }
    watches.add(
        incoming,
        WAIT,
        made,
        Response::error(
            ErrorCode::Timeout,
            "Still making the key; `sheprd signing status` shows it once done",
        ),
        cx,
    );
}

fn open(caller: &Caller, cx: &mut App) -> Response {
    in_window(caller, cx, |_, _, cx| {
        let view = cx.entity().downgrade();
        crate::settings_window::open_vault(view, None, cx);
        Response::done("Opening Vault in Settings.")
    })
}

/// Starts making the first key, with the page open for the person to see it
/// and to add it to GitHub.
fn create(caller: &Caller, cx: &mut App) -> Result<(), Response> {
    // An outside program has no person's word for it.
    if caller.via.is_some() {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "Only the person, or an agent in Sheprd, can make the signing key",
        ));
    }
    CommitKeys::create_first(cx).map_err(|why| match why {
        NotFirst::Exists => Response::done(
            "Agents already have a signing key, so none was made. `sheprd signing status` shows \
             which computers have it; the person copies or replaces it in Settings > Vault.",
        ),
        NotFirst::Busy => Response::error(
            ErrorCode::Busy,
            "Sheprd is reading or changing the signing key; try again in a moment",
        ),
        NotFirst::Unread => Response::error(
            ErrorCode::Failed,
            "Sheprd cannot read whether there is a signing key; the person can make a new one in \
             Settings > Vault",
        ),
    })?;
    open(caller, cx);
    Ok(())
}

/// The answer once the key is made, or could not be.
fn made(cx: &mut App) -> Option<Response> {
    if CommitKeys::busy(cx).is_some() {
        return None;
    }
    if CommitKeys::public(cx).is_some() {
        return Some(Response::done(
            "Made a signing key for agents and opened Settings > Vault. The person must add it \
             to GitHub there, as a Signing Key; until then its commits show as Unverified. Chats \
             started from now on sign with it, on the computers `sheprd signing status` lists.",
        ));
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
