//! A private copy of one host's settings files. Pages load and save it as
//! they do this computer's files, at local speed; [`Mirror::push`] then sends
//! what changed to the host, which refuses it when its file changed since.
use crate::{
    config::{Config, Theme, elsewhere::Files},
    herdr_settings::{self, Error, HostFile},
    i18n::{Localize, fl},
    settings_window::Loaded,
};
use sheprd_client::{RemoteHost, ScriptHost, SshLane, settings_files};
use std::{
    fs::File,
    path::Path,
    sync::{Arc, Mutex, PoisonError, atomic::AtomicBool},
};

type Read = dyn Fn(HostFile, &AtomicBool) -> Result<Option<String>, Error> + Send + Sync;
type Write = dyn Fn(HostFile, Option<&str>, &str, &AtomicBool) -> Result<(), Error> + Send + Sync;

const PREFIX: &str = "sheprd-host-settings-"; // i18n: data
const LOCK: &str = "lock"; // i18n: data

/// Marks `folder` as in use until the file is closed. The lock gets its name
/// only once it is held: [`sweep`] may run at any moment, and leaves a folder
/// without one alone.
fn claim(folder: &Path) -> std::io::Result<File> {
    let unnamed = folder.join("lock.new"); // i18n: data
    let lock = File::create_new(&unnamed)?;
    lock.try_lock()?;
    std::fs::rename(unnamed, folder.join(LOCK))?;
    Ok(lock)
}

/// Deletes the copies a crashed app left in the temporary folder `temp`: they
/// may hold private settings. One another running app still uses is locked.
pub(crate) fn sweep(temp: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    // Others share the folder; whatever they put there is not ours to touch.
    #[cfg(unix)]
    let me = tempfile::tempfile_in(temp)?.metadata()?.uid();
    for entry in std::fs::read_dir(temp)?.flatten() {
        let path = entry.path();
        let named = entry.file_name().to_string_lossy().starts_with(PREFIX);
        let Some(folder) = named
            .then(|| path.symlink_metadata().ok())
            .flatten()
            .filter(std::fs::Metadata::is_dir)
        else {
            continue;
        };
        #[cfg(unix)]
        if folder.uid() != me {
            continue;
        }
        #[cfg(not(unix))]
        let _ = folder;
        let unused = File::open(path.join(LOCK)).is_ok_and(|lock| lock.try_lock().is_ok());
        if unused {
            std::fs::remove_dir_all(&path)?;
        }
    }
    Ok(())
}

/// How a host's files are reached; tests swap in files that need no SSH.
#[derive(Clone)]
pub(in crate::settings_window) struct HostIo {
    pub(in crate::settings_window) read: Arc<Read>,
    pub(in crate::settings_window) write: Arc<Write>,
}

fn script_host(host: &RemoteHost) -> ScriptHost<'_> {
    match host {
        RemoteHost::Ssh(target) => ScriptHost::Ssh(target, SshLane::Quick),
        RemoteHost::Wsl(distro) => ScriptHost::Wsl(distro),
    }
}

impl HostIo {
    pub(super) fn of(host: &RemoteHost) -> Self {
        let (reader, writer) = (host.clone(), host.clone());
        Self {
            read: Arc::new(move |file, cancel| file.read(script_host(&reader), cancel)),
            write: Arc::new(move |file, expected, text, cancel| {
                file.write(script_host(&writer), expected, text, cancel)
            }),
        }
    }
}

/// The host's files as it last had them.
struct Known {
    sheprd: Option<String>,
    /// Why Herdr's file cannot be edited from here, though Sheprd's can.
    herdr: Result<Option<String>, String>,
}

impl Default for Known {
    fn default() -> Self {
        Self {
            sheprd: None,
            herdr: Ok(None),
        }
    }
}

/// What the host had, and the text to replace it with.
type Unsent = (Option<String>, String);

/// What a push sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::settings_window) struct Sent {
    /// Herdr's file changed, so its daemon has to read it again.
    pub(super) herdr: bool,
}

/// Every method blocks: call them only from a background worker.
pub(in crate::settings_window) struct Mirror {
    io: HostIo,
    files: Files,
    /// Also guards the copy itself, so hold it for local work only: every
    /// save and load waits for it.
    known: Mutex<Known>,
    /// Held while talking to the host, so one push or reread runs at a time.
    /// Taken before `known`.
    wire: Mutex<()>,
    cancel: Arc<AtomicBool>,
    /// Locked while the copy is in use, so [`sweep`] leaves it alone. Closed
    /// before the folder goes, as Windows needs.
    _lock: File,
    /// Deletes the copy, which may hold private settings, when dropped.
    _dir: tempfile::TempDir,
}

fn place(path: &Path, text: Option<&str>) -> crate::Result<()> {
    let current = settings_files::read(path)?;
    match text {
        // An unchanged file keeps its identity, which Herdr's editor checks.
        Some(text) if current.as_deref() == Some(text) => {}
        Some(text) => settings_files::replace(path, text)?,
        None if current.is_some() => std::fs::remove_file(path)?,
        None => {}
    }
    Ok(())
}

/// A folder only this user can read or write, whatever the umask, as Herdr's
/// editor demands.
fn private_dir(path: &Path) -> std::io::Result<()> {
    #[allow(unused_mut)]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

impl Mirror {
    /// Reads the host's files into a new copy.
    pub(super) fn open(io: HostIo, cancel: Arc<AtomicBool>) -> crate::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(PREFIX);
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let dir = builder.tempdir()?;
        let lock = claim(dir.path())?;
        // Not `sheprd` beside `herdr`: loading moves settings an older Sheprd
        // left in a sibling of that name.
        let (app, daemon) = (dir.path().join("app"), dir.path().join("daemon"));
        private_dir(&app)?;
        private_dir(&daemon)?;
        let mirror = Self {
            io,
            files: Files {
                sheprd: app.join("config-gpui.toml"),
                herdr: daemon.join("config.toml"),
            },
            known: Mutex::default(),
            wire: Mutex::default(),
            cancel,
            _lock: lock,
            _dir: dir,
        };
        mirror.refresh()?;
        Ok(mirror)
    }

    /// Copies the host's files again, dropping what was not sent.
    pub(super) fn refresh(&self) -> crate::Result<()> {
        let _wire = self.wire();
        let sheprd = (self.io.read)(HostFile::Sheprd, &self.cancel)?;
        let herdr = match (self.io.read)(HostFile::Herdr, &self.cancel) {
            Ok(text) => Ok(text),
            Err(
                error @ (Error::RemoteUnsafePath | Error::RemoteTooLarge | Error::RemoteUtf8(_)),
            ) => Err(error.to_string()),
            Err(error) => return Err(error.into()),
        };
        let mut known = self.known();
        *known = Known { sheprd, herdr };
        self.revert(&known)
    }

    fn wire(&self) -> std::sync::MutexGuard<'_, ()> {
        self.wire.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn overrides(&self) -> std::path::PathBuf {
        settings_files::overrides_path(&self.files.sheprd)
    }

    /// Puts the copy back to what the host last had.
    fn revert(&self, known: &Known) -> crate::Result<()> {
        place(&self.overrides(), known.sheprd.as_deref())?;
        place(
            &self.files.herdr,
            known.herdr.as_ref().ok().and_then(|text| text.as_deref()),
        )
    }

    /// Puts the copy back to what the host last had, without asking it.
    pub(super) fn restore(&self) -> crate::Result<()> {
        self.revert(&self.known())
    }

    /// After a push failed: shows what the host has now, or, when it cannot
    /// be reached, what it last had.
    pub(super) fn recover(&self) -> crate::Result<()> {
        self.refresh().or_else(|_| self.restore())
    }

    /// `text`, an error, without the copy's own path: the files it names are
    /// the host's.
    pub(super) fn on_host(&self, text: String) -> String {
        [&self.files.sheprd, &self.files.herdr]
            .into_iter()
            .filter_map(|file| file.parent())
            .fold(text, |text, folder| {
                text.replace(&folder.join("").display().to_string(), "")
            })
    }

    /// Runs `edit` with the copy as the settings files.
    pub(in crate::settings_window) fn edit<T>(&self, edit: impl FnOnce() -> T) -> T {
        let _copy = self.known();
        self.files.with(edit)
    }

    /// Loads the copy. `theme` is this window's own, which another host's
    /// settings never change.
    pub(in crate::settings_window) fn load(&self, theme: Theme) -> crate::Result<Loaded> {
        let known = self.known();
        let unreadable = known.herdr.as_ref().err().cloned();
        let (config, shared) = self
            .files
            .with(|| (Config::load(), herdr_settings::Settings::load()));
        drop(known);
        let (shared, error) = match (unreadable, shared) {
            (Some(error), _) => (None, Some(fl!("settings-error-load-herdr", error = error))),
            (None, Ok(shared)) => (Some(shared), None),
            (None, Err(error)) => (
                None,
                Some(fl!(
                    "settings-error-load-herdr",
                    error = self.on_host(error.localize())
                )),
            ),
        };
        Ok(Loaded {
            config: config?,
            theme,
            shared,
            error,
        })
    }

    /// Sends the files that differ from what the host has. Loading writes a
    /// first launch's overrides for a host without any; those stay here until
    /// something else changes. The copy can be changed again meanwhile.
    pub(in crate::settings_window) fn push(&self) -> crate::Result<Sent> {
        let _wire = self.wire();
        if let Some((before, text)) = self.unsent_sheprd()? {
            (self.io.write)(HostFile::Sheprd, before.as_deref(), &text, &self.cancel)?;
            self.known().sheprd = Some(text);
        }
        let mut sent = Sent::default();
        if let Some((before, text)) = self.unsent_herdr()? {
            (self.io.write)(HostFile::Herdr, before.as_deref(), &text, &self.cancel)?;
            self.known().herdr = Ok(Some(text));
            sent.herdr = true;
        }
        Ok(sent)
    }

    fn unsent_sheprd(&self) -> crate::Result<Option<Unsent>> {
        let known = self.known();
        let Some(text) = settings_files::read(&self.overrides())? else {
            return Ok(None);
        };
        let seeded = known.sheprd.is_none() && text == settings_files::OVERRIDES_SEED;
        let changed = !seeded && known.sheprd.as_ref() != Some(&text);
        Ok(changed.then(|| (known.sheprd.clone(), text)))
    }

    fn unsent_herdr(&self) -> crate::Result<Option<Unsent>> {
        let known = self.known();
        let (Some(text), Ok(before)) = (settings_files::read(&self.files.herdr)?, &known.herdr)
        else {
            return Ok(None);
        };
        Ok((before.as_ref() != Some(&text)).then(|| (before.clone(), text)))
    }
}
