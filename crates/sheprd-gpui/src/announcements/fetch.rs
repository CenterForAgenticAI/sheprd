//! Downloading the file and its signatures, as the relay list is
//! (`remote/public_relays.rs`). Blocking: runs on the background executor.

use super::Error;
use sheprd_announcements::{self as announcements, Announcements as File};
use sheprd_relay_directory::signed::Signatures;
use std::{path::Path, time::Duration};

/// How long the file and its signatures may take, each.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Downloads and checks the file, refusing one older than the newest taken
/// before, whose serial is kept at `serial_path`.
pub(super) fn fetch(serial_path: Option<&Path>) -> Result<File, Error> {
    let kept = serial_path.and_then(crate::remote::public_relays::kept_serial);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .build()
        .into();
    let bytes =
        download(&agent, announcements::URL, announcements::MAX_BYTES)?.ok_or(Error::Missing)?;
    // One signer is enough: a signature that could not be downloaded counts
    // as absent while the other vouches.
    let openpgp = download(
        &agent,
        announcements::OPENPGP_URL,
        announcements::MAX_SIGNATURE,
    )
    .ok()
    .flatten();
    let ed25519 = download(
        &agent,
        announcements::ED25519_URL,
        announcements::MAX_SIGNATURE,
    )
    .ok()
    .flatten();
    let file = take(&bytes, openpgp.as_deref(), ed25519.as_deref(), kept)?;
    if let Some(path) = serial_path
        && kept.is_none_or(|kept| file.serial > kept)
        && let Err(error) = crate::state_file::write(path, &file.serial)
    {
        tracing::warn!(%error, "Could not keep the announcements' serial");
    }
    Ok(file)
}

/// The file, once a signer vouched for `bytes` and it is fresh.
pub(super) fn take(
    bytes: &[u8],
    openpgp: Option<&[u8]>,
    ed25519: Option<&[u8]>,
    kept: Option<u64>,
) -> Result<File, Error> {
    let signatures = Signatures { openpgp, ed25519 };
    let now = crate::remote::public_relays::now();
    Ok(File::verify(bytes, signatures, now, kept)?.announcements)
}

/// The file at `url`, at most `limit` bytes of it, or `None` when the site
/// has none.
fn download(agent: &ureq::Agent, url: &str, limit: usize) -> Result<Option<Vec<u8>>, Error> {
    let mut response = match agent.get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(source) => return Err(Error::Download(source)),
    };
    // One byte past the limit, so a longer file is refused, not cut short.
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit as u64 + 1)
        .read_to_vec()
        .map_err(Error::Download)?;
    Ok(Some(bytes))
}
