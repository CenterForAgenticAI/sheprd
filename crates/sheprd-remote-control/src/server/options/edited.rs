//! The commands that read what this computer keeps, or change it from
//! standard input with `--offer`.

use super::{Invocation, ParseError};
use std::{ffi::OsString, path::PathBuf};

/// `tags`, `shortcuts`, `favorites`, `read`, or `relays`, then `[--offer] [--state-dir DIR]`, as `made`.
pub(super) fn parse_edited(
    mut args: impl Iterator<Item = OsString>,
    made: fn(Option<PathBuf>, bool) -> Invocation,
) -> Result<Invocation, ParseError> {
    let (mut state_dir, mut offer) = (None, false);
    while let Some(arg) = args.next() {
        let name = arg.to_str().unwrap_or_default().to_owned();
        match name.as_str() {
            "--state-dir" => {
                state_dir = Some(PathBuf::from(
                    args.next().ok_or(ParseError::Missing("--state-dir"))?,
                ));
            }
            "--offer" => offer = true,
            "-h" | "--help" => return Ok(Invocation::Help),
            _ => return Err(ParseError::Unknown(name)),
        }
    }
    Ok(made(state_dir, offer))
}
