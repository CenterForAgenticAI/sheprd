//! `sheprd signing`: the key agents sign commits with, by its public half.
use super::{Context, Output, unexpected};
use crate::control::protocol::{
    Request, Response,
    signing::{Protection, Reply, SigningOp, State},
};

pub(super) fn signing(op: SigningOp, context: &Context) -> crate::Result<Output> {
    match context.call(Request::Signing, op)? {
        Response::Done { message } => Ok(Output::message(message)),
        Response::Signing { reply } => Output::data(text(&reply), &reply),
        response => Err(unexpected(response)),
    }
}

fn text(reply: &Reply) -> String {
    let mut lines = vec![reply.public.clone().unwrap_or_else(|| {
        "No signing key for agents. The person can create one in Settings > Vault.".into()
    })];
    lines.extend(reply.computers.iter().map(|computer| {
        let state = match (computer.state, computer.protection) {
            (State::Holds, Some(Protection::Tpm)) => "has the key, sealed by its TPM",
            (State::Holds, Some(Protection::Keychain)) => "has the key, in its Keychain",
            (State::Holds, Some(Protection::Keyring)) => "has the key, in its desktop keyring",
            (State::Holds, _) => "has the key",
            (State::Left, _) => "left the fleet",
            (State::New, _) => {
                "joined after the key was made; the person can copy it there in Settings > Vault"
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
        format!("{name}: {state}{kept}")
    }));
    lines.join("\n")
}

#[cfg(test)]
mod tests;
