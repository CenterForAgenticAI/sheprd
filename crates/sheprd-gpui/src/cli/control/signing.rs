use super::{Args, CliError};
use crate::control::protocol::signing::SigningOp;

pub(super) fn parse(args: &mut Args) -> Result<SigningOp, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(SigningOp::Status);
    };
    match verb.to_str() {
        Some("status") => Ok(SigningOp::Status),
        Some("create") => Ok(SigningOp::Create),
        Some("open") => Ok(SigningOp::Open),
        _ => Err(super::unknown("signing", verb)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
