//! `sheprd-automate personal put|remove`: atomic management of synced personal
//! scripts under `~/.config/herdr-automate/automations/synced/`. Syncing never
//! overwrites hand-edited local scripts and never auto-approves a script.

use super::PersonalAction;
use crate::{
    Error, Result,
    fingerprint::Fingerprint,
    paths::{Paths, private_dir, private_file},
    runner::now,
    scan,
    store::Store,
};
use sheprd_automation::{Limits, MAX_SCRIPT_BYTES, Plan, Source};
use std::{
    fs,
    io::{self, Read, Write},
    path::PathBuf,
};

pub(super) fn execute(paths: &Paths, store: &Store, action: &PersonalAction) -> Result<String> {
    match action {
        PersonalAction::Put { name, sha256 } => {
            let mut input = io::stdin().lock();
            put_from_reader(paths, store, name, sha256.as_deref(), &mut input)
        }
        PersonalAction::Remove { name } => remove(paths, store, name),
    }
}

pub(crate) fn put_from_reader(
    paths: &Paths,
    store: &Store,
    name: &str,
    expected_sha256: Option<&str>,
    reader: &mut impl Read,
) -> Result<String> {
    let filename = sanitize_filename(name)?;
    let mut bytes = Vec::new();
    let cap = MAX_SCRIPT_BYTES + 1;
    reader
        .take(cap)
        .read_to_end(&mut bytes)
        .map_err(Error::io(&filename))?;
    if bytes.len() as u64 > MAX_SCRIPT_BYTES {
        return Err(sheprd_automation::Error::TooLarge {
            size: bytes.len() as u64,
            limit: MAX_SCRIPT_BYTES,
        }
        .into());
    }
    let text = String::from_utf8(bytes).map_err(|err| Error::Io {
        path: PathBuf::from(&filename),
        source: io::Error::new(io::ErrorKind::InvalidData, err),
    })?;
    let stem = filename.trim_end_matches(".luau");
    let source = Source::new(stem, text);
    if let Some(expected) = expected_sha256
        && source.hash != expected
    {
        return Err(Error::HashMismatch {
            expected: expected.to_owned(),
            found: source.hash,
        });
    }
    let plan = Plan::build(&source, Limits::default())?;
    if plan.uses_run() {
        return Err(Error::PersonalCannotRun);
    }
    let dir = paths.synced_personal();
    private_dir(&dir).map_err(Error::io(&dir))?;
    let dest = dir.join(&filename);
    let tmp = dir.join(format!(".{filename}.{}.tmp", std::process::id()));
    {
        let mut file = private_file()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp)
            .map_err(Error::io(&tmp))?;
        file.write_all(source.text.as_bytes())
            .map_err(Error::io(&tmp))?;
        file.sync_all().map_err(Error::io(&tmp))?;
    }
    fs::rename(&tmp, &dest).map_err(Error::io(&dest))?;
    let canonical = fs::canonicalize(&dest).unwrap_or(dest);
    let path_text = canonical.to_string_lossy().into_owned();
    let fingerprint = Fingerprint::of(&source, &plan, None);
    let row = scan::row(
        &source,
        Ok(&plan),
        Some(&fingerprint),
        path_text.clone(),
        None,
        now(),
    );
    store.put_script(&row)?;
    let short = source.hash.get(..12).unwrap_or(&source.hash);
    Ok(format!(
        "synced personal script {filename} (sha256 {short}) at {path_text}; review and approve it before it runs"
    ))
}

pub(crate) fn remove(paths: &Paths, store: &Store, name: &str) -> Result<String> {
    let filename = sanitize_filename(name)?;
    let dest = paths.synced_personal().join(&filename);
    if !dest.exists() {
        return Ok(format!("{filename} was not synced on this host"));
    }
    let canonical = fs::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
    fs::remove_file(&dest).map_err(Error::io(&dest))?;
    let path_text = canonical.to_string_lossy().into_owned();
    let _ = store.delete_script(&path_text);
    Ok(format!("removed synced personal script {filename}"))
}

/// Validates a plain script filename (e.g. `review` or `review.luau`) with no
/// directory separators, traversal segments, or hidden leading dots.
pub(crate) fn sanitize_filename(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_control)
    {
        return Err(Error::InvalidScriptName(name.to_owned()));
    }
    let filename = if trimmed.ends_with(".luau") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.luau")
    };
    if filename.len() > 128 || filename == ".luau" {
        return Err(Error::InvalidScriptName(name.to_owned()));
    }
    Ok(filename)
}
