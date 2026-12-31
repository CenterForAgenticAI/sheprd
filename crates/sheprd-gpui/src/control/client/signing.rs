//! `sheprd signing`: the key agents sign commits with, by its public half.
use super::{Context, Output, unexpected};
use crate::control::protocol::{
    ErrorCode, Request, Response,
    signing::{Approval, Protection, Reply, SigningOp, State},
};
use sheprd_client::commit_key;
use std::path::Path;

pub(super) fn signing(op: SigningOp, context: &Context) -> crate::Result<Output> {
    // The app checks its own computer. It may run on another, and not know
    // of a key another Sheprd put here, whose place a new one would take.
    if op == SigningOp::Create
        && let Some(dir) = commit_key::dir()
        && known(&dir)?
    {
        return Ok(Output::message(KNOWN));
    }
    match context.call(Request::Signing, op)? {
        Response::Done { message } => Ok(Output::message(message)),
        Response::Signing { reply } => Output::data(text(&reply), &reply),
        response => Err(unexpected(response)),
    }
}

const KNOWN: &str = "Agents already have a signing key, so none was made. If this computer does \
                     not sign with it, the person can copy it here in Settings > Commit signing.";

/// Whether the computer this runs on was told of a key. One that cannot be
/// read may be in use.
fn known(dir: &Path) -> crate::Result<bool> {
    match commit_key::held(dir) {
        Ok(held) => Ok(held.is_some_and(|held| held.key.public().is_some())),
        Err(error) => Err(crate::control::Error::Rejected {
            code: ErrorCode::Failed,
            message: format!(
                "Could not read whether this computer has a signing key, so none was made: {error}"
            ),
        }
        .into()),
    }
}

fn text(reply: &Reply) -> String {
    let mut lines = vec![reply.public.clone().unwrap_or_else(|| {
        "No signing key for agents. The person can create one in Settings > Commit signing, or have an \
         agent run `sheprd signing create`."
            .into()
    })];
    if reply.public.is_some() {
        let how = match reply.approval {
            Approval::Ask => "Commits wait in their chat until the person approves them.",
            Approval::AtOnce => "Commits are signed at once, without asking.",
        };
        lines.push(how.into());
    }
    lines.extend(reply.computers.iter().map(|computer| {
        let state = match (computer.state, computer.protection) {
            (State::Holds, Some(Protection::Tpm)) => "has the key, sealed by its TPM",
            (State::Holds, Some(Protection::Keychain)) => "has the key, in its Keychain",
            (State::Holds, Some(Protection::Keyring)) => "has the key, in its desktop keyring",
            (State::Holds, _) => "has the key",
            (State::Left, _) => "left the fleet",
            (State::New, _) => {
                "joined after the key was made; the person can copy it there in Settings > Commit signing"
            }
            (State::Old, _) => "needs a newer Sheprd",
            (State::Other, _) => "has a newer key from another computer",
            (State::Removed, _) => "removed",
            (State::Unprotected, _) => "cannot protect the key, so commits there are unsigned",
            (State::Unreachable, _) => "cannot be reached",
            (State::Waiting, _) => "not asked yet",
        };
        let kept = if computer.kept && computer.state != State::Holds {
            "; may still have a key"
        } else {
            ""
        };
        let name = crate::notifications::safe_text(&computer.name, 80);
        let unasked = if computer.unasked {
            "; has not heard that commits wait, so it signs without asking"
        } else {
            ""
        };
        format!("{name}: {state}{kept}{unasked}")
    }));
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
