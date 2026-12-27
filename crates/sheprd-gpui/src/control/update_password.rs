//! The account password `sheprd update install --confirmed --password-stdin`
//! reads: another Sheprd, whose user typed it, pipes it in over SSH to
//! authorize a Linux package update here. It is never an argument, so it
//! stays out of shell history and the process list, and nothing here
//! prints or logs it.

mod error;

pub(crate) use error::Error;

use sheprd_control_protocol::protocol::settings::UpdatePassword;
use std::io::Read;
use zeroize::Zeroizing;

/// The most read: far past any real password and its line ending.
pub(crate) const MAX_INPUT: usize = 4096;

/// The password in `input`: its first line, without the line ending.
pub(crate) fn read(input: impl Read) -> Result<UpdatePassword, Error> {
    let mut bytes = Zeroizing::new(Vec::new());
    input
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::Read)?;
    if bytes.len() > MAX_INPUT {
        return Err(Error::TooLong);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| Error::Text)?;
    let line = text.split(['\n', '\r']).next().unwrap_or_default();
    if line.is_empty() || line.contains('\0') {
        return Err(Error::Empty);
    }
    Ok(UpdatePassword::new(line.to_owned()))
}

#[cfg(test)]
mod tests;
