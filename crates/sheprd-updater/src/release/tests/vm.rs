//! Sheprd VM's releases: found by tag, signed under a schema of their own, and
//! never mistaken for the desktop app's.
use super::*;

const TAGS: &str =
    "https://api.github.com/repos/sheprd-labs/sheprd/git/matching-refs/tags/vm-menubar-v";
const NAME: &str = "Sheprd-VM-20260920.12-arm64-apple-darwin.app.tar.gz";

fn vm_manifest() -> Manifest {
    Manifest {
        schema: 7,
        version: "20260920.12".into(),
        assets: vec![Asset {
            target: "aarch64-apple-darwin".into(),
            name: NAME.into(),
            size: 3,
            sha256: hex(&Sha256::digest(b"abc")),
        }],
    }
}

fn release_json(version: &str, assets: &[(&str, usize)], body: &str) -> Vec<u8> {
    let assets: Vec<_> = assets
        .iter()
        .map(|(name, size)| {
            serde_json::json!({
                "name": name,
                "size": size,
                "browser_download_url": format!(
                    "https://github.com/sheprd-labs/sheprd/releases/download/vm-menubar-v{version}/{name}"
                ),
            })
        })
        .collect();
    serde_json::json!({
        "tag_name": format!("vm-menubar-v{version}"),
        "draft": false,
        "prerelease": true,
        "assets": assets,
        "body": body,
    })
    .to_string()
    .into_bytes()
}

/// Checks from `current` against three releases, listed as GitHub does: by
/// tag name as text, which puts `.12` before `.9`.
fn check(
    current: &str,
    manifest: &Manifest,
) -> anyhow::Result<(Result<Option<Offer>>, Vec<String>)> {
    check_release(
        Some(parse_version(current).context("installed version")?),
        manifest,
    )
}

fn check_release(
    installed: Option<crate::release::vm::Version>,
    manifest: &Manifest,
) -> anyhow::Result<(Result<Option<Offer>>, Vec<String>)> {
    let key = SigningKey::from_bytes(&[42; 32]);
    let bytes = serde_json::to_vec(manifest)?;
    let signature = key.sign(&bytes).to_bytes().to_vec();
    let mut asked = Vec::new();
    let offer = find_offer(
        installed,
        &hex(key.verifying_key().as_bytes()),
        UpdateChannel::Stable,
        Format::Vm,
        "aarch64-apple-darwin",
        &AtomicBool::new(false),
        |url, _| {
            asked.push(url.to_owned());
            let version = |tail: &str| url.ends_with(&format!("/tags/vm-menubar-v{tail}"));
            if url == TAGS {
                let tags = ["20260920.12", "20260920.9", "20260919.40", "oops"];
                let tags: Vec<_> = tags
                    .iter()
                    .map(|tag| serde_json::json!({ "ref": format!("refs/tags/vm-menubar-v{tag}") }))
                    .collect();
                Ok(serde_json::to_vec(&tags)?)
            } else if version("20260920.12") {
                Ok(release_json(
                    "20260920.12",
                    &[
                        (NAME, 3),
                        ("vm-update-manifest.json", bytes.len()),
                        ("vm-update-manifest.sig", 64),
                    ],
                    "Intro.\n\n- **Install:** by hand\n\n### Fixed\n- [vm] Newest fix\n",
                ))
            } else if version("20260920.9") {
                Ok(release_json(
                    "20260920.9",
                    &[],
                    "### Added\n- [vm] Skipped feature\n",
                ))
            } else if url.ends_with("/vm-update-manifest.json") {
                Ok(bytes.clone())
            } else if url.ends_with("/vm-update-manifest.sig") {
                Ok(signature.clone())
            } else {
                Err(Error::HttpStatus(404))
            }
        },
    );
    Ok((offer, asked))
}

#[test]
fn remote_vm_install_has_no_installed_version_or_history() -> anyhow::Result<()> {
    let (offer, asked) = check_release(None, &vm_manifest())?;
    let offer = offer?.context("a signed installer")?;
    assert_eq!(offer.asset.name, NAME);
    assert!(offer.notes.is_empty());
    assert!(!asked.iter().any(|url| url.ends_with("20260920.9")));
    Ok(())
}

#[test]
fn the_newest_tag_is_offered_with_the_notes_of_those_skipped() -> anyhow::Result<()> {
    let (offer, asked) = check("20260919.40", &vm_manifest())?;
    // Each request counts against the 60 an hour GitHub allows.
    assert_eq!(asked.iter().filter(|url| *url == TAGS).count(), 1);
    let offer = offer?.context("an update")?;
    assert_eq!(offer.manifest.version, "20260920.12");
    let changes: Vec<_> = note_changes(&offer.notes)
        .into_iter()
        .map(|change| (change.kind, change.text))
        .collect();
    assert_eq!(
        changes,
        [
            (ChangeKind::Added, "Skipped feature".to_owned()),
            (ChangeKind::Fixed, "Newest fix".to_owned()),
        ]
    );
    Ok(())
}

/// Publishing can fail after the tag was made.
#[test]
fn tags_without_a_published_release_are_passed_over() -> anyhow::Result<()> {
    let newest = |status: u16| {
        super::super::vm::newer((20260919, 40), &mut |url, _| {
            if url == TAGS {
                let tags = ["20260920.12", "20260920.9"];
                let tags: Vec<_> = tags
                    .iter()
                    .map(|tag| serde_json::json!({ "ref": format!("refs/tags/vm-menubar-v{tag}") }))
                    .collect();
                Ok(serde_json::to_vec(&tags).map_err(Error::ReleaseJson)?)
            } else if url.ends_with("/vm-menubar-v20260920.9") {
                Ok(release_json("20260920.9", &[], ""))
            } else {
                Err(Error::HttpStatus(status))
            }
        })
    };
    let found = newest(404)?.context("the published release")?;
    assert_eq!(found.release.version, "20260920.9");
    assert!(found.skipped.is_empty());
    // A server that fails says nothing about what is published.
    assert!(matches!(newest(500), Err(Error::HttpStatus(500))));
    Ok(())
}

#[test]
fn a_current_copy_asks_only_for_the_tags() -> anyhow::Result<()> {
    let (offer, asked) = check("20260920.12", &vm_manifest())?;
    assert!(offer?.is_none());
    assert_eq!(asked, [TAGS]);
    Ok(())
}

#[test]
fn a_manifest_of_the_desktop_app_is_refused() -> anyhow::Result<()> {
    let mut desktop = fixture();
    desktop.version = "20260920.12".into();
    desktop.assets[0].name = "sheprd-20260920.12-macos-universal.app.tar.gz".into();
    let (offer, _) = check("20260919.40", &desktop)?;
    assert!(matches!(offer, Err(Error::ManifestSchema)));

    // Nor may either family list the other's asset under its own schema.
    let mut mixed = vm_manifest();
    mixed.schema = 1;
    let (offer, _) = check("20260919.40", &mixed)?;
    assert!(matches!(offer, Err(Error::ManifestAsset)));
    Ok(())
}

#[test]
fn only_exact_vm_addresses_are_requested() {
    let root = "https://github.com/sheprd-labs/sheprd/releases/download";
    for url in [
        TAGS.to_owned(),
        format!("{root}/vm-menubar-v20260920.12/{NAME}"),
        "https://api.github.com/repos/sheprd-labs/sheprd/releases/tags/vm-menubar-v20260920.12"
            .to_owned(),
    ] {
        assert!(repository::initial(&url).is_ok(), "{url}");
    }
    for url in [
        format!("{TAGS}20260920"),
        format!("{root}/android-v20260920.12/{NAME}"),
        format!("{root}/vm-menubar-v1/{NAME}"),
        "https://api.github.com/repos/sheprd-labs/sheprd/releases/tags/vm-menubar-v../latest"
            .to_owned(),
    ] {
        assert!(repository::initial(&url).is_err(), "{url}");
    }
    // A redirect may not swap one app's release for the other's.
    assert!(
        repository::redirect(
            &format!("{root}/vm-menubar-v20260920.12/{NAME}"),
            &format!("{root}/v20260920.12/{NAME}"),
        )
        .is_err()
    );
}
