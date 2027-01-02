//! The files behind Sheprd's settings, as the app and
//! `herdr-remote-control enroll` both handle them: `config-gpui.toml`, which
//! is managed unless it predates overrides, `config-gpui.local.toml`, the
//! user's overrides, and the lock that keeps their writers apart.
use std::{
    fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use sheprd_chat_protocol::PiProgram;

pub mod notifications;

/// The first line of Sheprd's managed `sheprd/config-gpui.toml`, which it
/// rewrites at every launch and never reads. A file without it is a
/// personal config from before `config-gpui.local.toml`, which Sheprd moves
/// into that file.
pub const MANAGED_HEADER: &str = "# DO NOT EDIT -- WILL BE OVERWRITTEN";

/// What Sheprd's first launch writes to `sheprd/config-gpui.local.toml`.
/// Existing overrides and moved personal configs are never rewritten, so
/// settings placed here reach new installs without changing what current
/// users see.
// i18n: data
pub const OVERRIDES_SEED: &str = "# Sheprd overrides. Saved changes reload automatically.\n# Unset keys inherit config-gpui.toml; tables merge key by key.\n\n# New installs start with the roomy rounded sidebar. Remove this line for\n# the managed default, or pick another layout listed in config-gpui.toml.\nlayout = \"comfortable-rounded\"\n";

/// Where a host's settings stand, from a personal `config-gpui.toml` and
/// the overrides beside it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    /// Neither exists: first launch seeds the overrides.
    Fresh,
    /// Only a personal file: Sheprd moves it into the overrides.
    Personal,
    /// Only overrides, the state of a current install.
    Overrides,
    /// A byte-identical copy of the personal file: a move Sheprd began and
    /// finishes next.
    Moving,
    /// Both exist and differ, which Sheprd leaves for a person to settle.
    Conflict,
}

impl State {
    pub fn of(personal: Option<&str>, overrides: Option<&str>) -> Self {
        match (personal, overrides) {
            (None, None) => Self::Fresh,
            (Some(_), None) => Self::Personal,
            (None, Some(_)) => Self::Overrides,
            (Some(personal), Some(overrides)) if personal == overrides => Self::Moving,
            (Some(_), Some(_)) => Self::Conflict,
        }
    }
}

/// `text` when it is a personal `config-gpui.toml` rather than the managed
/// one. Compares the first line so Windows checkouts and editors can use
/// CRLF.
pub fn personal(text: &str) -> Option<&str> {
    (text.lines().next() != Some(MANAGED_HEADER)).then_some(text)
}

/// The overrides beside the settings at `path`.
pub fn overrides_path(path: &Path) -> PathBuf {
    path.with_extension("local.toml")
}

/// The lock beside the settings at `path`.
pub fn lock_path(path: &Path) -> PathBuf {
    path.with_extension("lock")
}

/// Opens the lock file at `path`, unlocked, creating it when missing. On
/// Windows a denial a below-medium integrity level explains says so (#357).
pub fn open_lock(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    let opened = open_regular(path, &mut options);
    #[cfg(windows)]
    {
        opened.map_err(crate::integrity::explain_denial)
    }
    #[cfg(not(windows))]
    {
        opened
    }
}

/// Open the named file itself. A substituted pipe must never stall a
/// blocking worker and a lock must never create a symlink's missing target.
fn open_regular(path: &Path, options: &mut fs::OpenOptions) -> io::Result<fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// A paired device may edit only a regular settings file. Check the
/// descriptor as well as the path so a link swap does not redirect a read.
pub fn open_for_remote_read(path: &Path) -> io::Result<fs::File> {
    check_remote_file(&path.symlink_metadata()?)?;
    let file = open_regular(path, fs::OpenOptions::new().read(true))?;
    check_remote_file(&file.metadata()?)?;
    Ok(file)
}

fn check_remote_file(meta: &fs::Metadata) -> io::Result<()> {
    if !meta.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if meta.nlink() != 1 || meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

/// Under the settings lock, stage a private replacement and check the
/// original contents (or require a new file). Authorize only the final
/// rename so the guard need not cover the upload, sync or comparison.
pub fn write_for_remote<G, E: From<io::Error>>(
    path: &Path,
    expected: Option<&str>,
    text: &str,
    authorize: impl FnOnce() -> Result<G, E>,
) -> Result<bool, E> {
    let file = temporary(parent(path), text)?;
    if let Some(expected) = expected {
        let mut current = Vec::new();
        open_for_remote_read(path)?
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut current)?;
        if current != expected.as_bytes() {
            return Ok(false);
        }
    }
    let _guard = authorize()?;
    if expected.is_some() {
        file.persist(path).map_err(|error| error.error)?;
    } else {
        file.persist_noclobber(path).map_err(|error| error.error)?;
    }
    Ok(true)
}

/// A settings file's text, `None` when there is none. A link to nothing
/// reads as none too; [`create`] refuses to replace it.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Creates the file at `path`, failing when anything is there, even a link
/// to nothing: that may be a checkout not mounted yet.
pub fn create(path: &Path, text: &str) -> io::Result<()> {
    temporary(parent(path), text)?
        .persist_noclobber(path)
        .map_err(|error| error.error)?;
    Ok(())
}

/// Replaces the file at `path` whole, so a write cut short never leaves
/// half of one.
pub fn replace(path: &Path, text: &str) -> io::Result<()> {
    // rename(2) replaces a symlink instead of writing through it, so write
    // to the file the link points at. A missing path keeps its own name.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = parent(&target);
    fs::create_dir_all(parent)?;
    temporary(parent, text)?
        .persist(&target)
        .map_err(|error| error.error)?;
    Ok(())
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// A private file in `dir` holding `text`, on disk.
fn temporary(dir: &Path, text: &str) -> io::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Why the pi-program settings could not be read.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The settings directory could not be located.
    #[error("failed to locate the settings directory")]
    ConfigDir(#[from] crate::local_path::PathError),
    /// A settings file could not be read.
    #[error("failed to read settings file `{}`", .path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// A settings file is not valid TOML.
    #[error("failed to parse settings file `{}`", .path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },
}

/// The pi-family program this host's Sheprd settings start new Pi chats
/// with: `[chat] pi_program` from the user's overrides, then the managed
/// file, then a legacy personal config. `Ok(None)` when unset or not a
/// known program, which starts the first installed one; `Err` when a
/// settings file exists but cannot be read or parsed. The hub and the
/// isolated bots read the key through this resolver; the desktop app reads
/// the same `[chat] pi_program` through its serde `ChatConfig`, so the two
/// readers must agree on what the key means.
pub fn chat_pi_program() -> Result<Option<PiProgram>, SettingsError> {
    let dir = crate::local_path::config_dir()?;
    chat_pi_program_at(&dir.join("config-gpui.toml"))
}

/// [`chat_pi_program`] for the settings file at `path`.
pub fn chat_pi_program_at(path: &Path) -> Result<Option<PiProgram>, SettingsError> {
    fn name(doc: &toml::Table) -> Option<String> {
        doc.get("chat")?
            .as_table()?
            .get("pi_program")?
            .as_str()
            .map(str::to_owned)
    }
    let (overrides, settings) = settings_tables(path)?;
    Ok(overrides
        .as_ref()
        .and_then(name)
        .or_else(|| settings.as_ref().and_then(name))
        .and_then(|found| PiProgram::from_name(&found)))
}

/// The overrides beside the settings at `path`, then those settings. When
/// neither exists, a legacy personal config in the old directory stands in.
/// A file that exists but cannot be read or parsed is an error, not an
/// absence.
fn settings_tables(
    path: &Path,
) -> Result<(Option<toml::Table>, Option<toml::Table>), SettingsError> {
    let (overrides, settings) = settings_paths(path);
    Ok((table(&overrides)?, table(&settings)?))
}

/// The same two tables for a reader that treats settings it cannot read as
/// unset: each file is read on its own, so a broken one never hides what the
/// other says.
pub fn readable_tables(path: &Path) -> (Option<toml::Table>, Option<toml::Table>) {
    let (overrides, settings) = settings_paths(path);
    (
        table(&overrides).ok().flatten(),
        table(&settings).ok().flatten(),
    )
}

/// The overrides and settings files that apply for the settings at `path`.
fn settings_paths(path: &Path) -> (PathBuf, PathBuf) {
    let overrides = overrides_path(path);
    let exists = fs::symlink_metadata(&overrides).is_ok() || fs::symlink_metadata(path).is_ok();
    if !exists
        && let Some(legacy_dir) = path
            .parent()
            .and_then(crate::local_path::legacy_config_dir_for)
    {
        let legacy = legacy_dir.join("config-gpui.toml");
        return (overrides_path(&legacy), legacy);
    }
    (overrides, path.to_path_buf())
}

/// The settings file at `path`, `None` when there is none.
fn table(path: &Path) -> Result<Option<toml::Table>, SettingsError> {
    let text = read(path).map_err(|source| SettingsError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    text.map(|text| text.parse::<toml::Table>())
        .transpose()
        .map_err(|source| SettingsError::Parse {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
