//! Sheprd VM's releases. They are prereleases, so that GitHub's latest release
//! stays the desktop app's, and are found by their tags.
use super::{
    Error, METADATA_LIMIT, Product, RELEASE_LIST_LIMIT, Release, Result, UpdateChannel,
    parse_version, repository::Repository, validate_release,
};
use serde::Deserialize;

/// How many releases' notes are read for one offer. Each costs a request of
/// the 60 an hour GitHub allows an address.
const MAX_NOTES: usize = 10;

#[derive(Deserialize)]
struct Tag {
    #[serde(rename = "ref")]
    name: String,
}

/// How many tags without a release are passed over to find the newest one.
const MAX_UNPUBLISHED: usize = 5;

pub(super) type Version = (u64, u64);

/// The versions tagged after `current`, newest first. Tags of any other shape
/// are not releases.
fn tagged(
    current: Version,
    fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> Result<Vec<Version>> {
    let listing = fetch(&Repository::Sheprd.tags(Product::Vm), RELEASE_LIST_LIMIT)?;
    let tags: Vec<Tag> = serde_json::from_slice(&listing).map_err(Error::ReleaseJson)?;
    let mut versions: Vec<Version> = tags
        .iter()
        .filter_map(|tag| {
            let name = tag.name.strip_prefix("refs/tags/")?;
            parse_version(name.strip_prefix(Product::Vm.tag_prefix())?)
        })
        .filter(|version| *version > current)
        .collect();
    versions.sort_unstable_by(|a, b| b.cmp(a));
    Ok(versions)
}

fn release(
    (day, counter): Version,
    fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> Result<Release> {
    let url = Repository::Sheprd.release(Product::Vm, &format!("{day}.{counter}"));
    let release = serde_json::from_slice(&fetch(&url, METADATA_LIMIT)?);
    validate_release(
        release.map_err(Error::ReleaseJson)?,
        Product::Vm,
        UpdateChannel::Beta,
    )
}

/// A release to move to.
pub(super) struct Newer {
    pub(super) release: Release,
    /// The versions between it and the current one, newest first.
    pub(super) skipped: Vec<Version>,
}

/// The newest release after `current`. A tag exists before its release is
/// published, and stays when publishing fails, so those without one are passed
/// over. Any other failure ends the check, rather than offer an older version.
pub(super) fn newer(
    current: Version,
    fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> Result<Option<Newer>> {
    let versions = tagged(current, fetch)?;
    for (index, &version) in versions.iter().enumerate().take(MAX_UNPUBLISHED) {
        let release = match release(version, fetch) {
            Err(Error::HttpStatus(404)) => continue,
            release => release?,
        };
        // The release asked for, whatever the answer calls itself.
        if parse_version(&release.version) != Some(version) {
            return Err(Error::ReleaseVersion);
        }
        return Ok(Some(Newer {
            release,
            skipped: versions.iter().skip(index + 1).copied().collect(),
        }));
    }
    Ok(None)
}

/// What `target` and the releases `skipped` before it changed. A release whose
/// notes cannot be read is left out: notes never hold up an update.
pub(super) fn notes(
    target: &Release,
    skipped: Vec<Version>,
    fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> String {
    let earlier = skipped
        .into_iter()
        .take(MAX_NOTES - 1)
        .filter_map(|version| release(version, fetch).ok()?.body);
    std::iter::once(target.body.clone().unwrap_or_default())
        .chain(earlier)
        .collect::<Vec<_>>()
        .join("\n\n")
}
