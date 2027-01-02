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
    if reply.approval == Approval::Phone {
        return on_phone(reply);
    }
    let mut lines = vec![reply.public.clone().unwrap_or_else(|| {
        "No signing key for agents. The person can create one in Settings > Commit signing, or have an \
         agent run `sheprd signing create`."
            .into()
    })];
    lines.extend(reply.fingerprint.clone());
    if reply.public.is_some() {
        let how = if reply.approval == Approval::Ask {
            "Commits wait in their chat until the person approves them."
        } else {
            "Commits are signed at once, without asking."
        };
        lines.push(how.into());
    }
    lines.extend(computers(reply));
    lines.join("\n")
}

/// What signs, by device, when no computer does.
fn on_phone(reply: &Reply) -> String {
    let mut lines = vec![
        "The person signs commits on their phone; without it, a commit fails after 10 minutes."
            .to_owned(),
    ];
    if reply.devices.is_empty() {
        lines.push(
            "No phone that signs is paired with this computer: the person sets one up in Settings \
             > Commit Signing on it."
                .into(),
        );
    }
    lines.extend(reply.devices.iter().map(|device| {
        let name = crate::notifications::safe_text(&device.name, 80);
        let print = device.fingerprint.as_deref().unwrap_or(&device.public);
        format!("{name}: signs, {print}")
    }));
    lines.extend(computers(reply));
    lines.join("\n")
}

fn computers(reply: &Reply) -> impl Iterator<Item = String> + '_ {
    reply.computers.iter().map(|computer| {
        let state = match (computer.state, computer.protection) {
            (State::Holds, Some(Protection::Tpm)) => "has the key, sealed by its TPM",
            (State::Holds, Some(Protection::Keychain)) => "has the key, in its Keychain",
            (State::Holds, Some(Protection::Keyring)) => "has the key, in its desktop keyring",
            (State::Holds, _) => "has the key",
            (State::Left, _) => "left the fleet",
            (State::New, _) => {
                "joined after the key was made; the person can copy it there in Settings > Commit signing"
            }
            (State::Old, _) => "sheprd-remote-control is missing or too old for signing",
            (State::Other, _) => "has a newer key from another computer",
            (State::Phone, _) => "asks the person's phone",
            (State::Phoneless, _) => "has no paired phone that signs, so commits there fail",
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
        let unasked = match reply.approval {
            _ if !computer.unasked => "",
            Approval::Phone => "; can sign without the person until its key is removed",
            _ => "; has not heard that commits wait, so it signs without asking",
        };
        format!("{name}: {state}{kept}{unasked}")
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
