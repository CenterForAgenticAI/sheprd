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

type Version = (u64, u64);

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

/// The newest release after `current`.
pub(super) fn newer(
    current: Version,
    fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> Result<Option<Release>> {
    let newest = tagged(current, fetch)?.into_iter().next();
    let Some(version) = newest else {
        return Ok(None);
    };
    let release = release(version, fetch)?;
    // The release asked for, whatever the answer calls itself.
    if parse_version(&release.version) != Some(version) {
        return Err(Error::ReleaseVersion);
    }
    Ok(Some(release))
}

/// What `target` and the releases skipped before it changed. A release whose
/// notes cannot be read is left out: notes never hold up an update.
pub(super) fn notes(
    current: Version,
    target: &Release,
    fetch: &mut impl FnMut(&str, usize) -> Result<Vec<u8>>,
) -> String {
    let newest = parse_version(&target.version);
    let skipped = tagged(current, fetch).unwrap_or_default();
    let mut notes = vec![target.body.clone().unwrap_or_default()];
    for version in skipped
        .into_iter()
        .filter(|version| Some(*version) < newest)
        .take(MAX_NOTES - 1)
    {
        if let Ok(release) = release(version, fetch) {
            notes.extend(release.body);
        }
    }
    notes.join("\n\n")
}
