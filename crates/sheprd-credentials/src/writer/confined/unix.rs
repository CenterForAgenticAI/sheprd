//! A file's place under a root, held by a handle on its directory.

use super::{Error, TEMP_TRIES, names, refuse_symlink, temp_name};
use rustix::{
    fs::{
        AtFlags, CWD, FileType, Mode, OFlags, fchmod, fstat, mkdirat, openat, renameat, statat,
        unlinkat,
    },
    io::Errno,
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{Read as _, Write as _},
    os::fd::OwnedFd,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

/// One file under a root, whose directory was reached without following a
/// symlink and is held open: later steps act in that directory whatever its
/// path names by then.
pub(in crate::writer) struct Place {
    dir: OwnedFd,
    leaf: OsString,
    path: PathBuf,
}

impl Place {
    /// `relative` under `root`, creating missing directories when `create`;
    /// `None` when one is missing and it does not.
    pub(in crate::writer) fn open(
        root: &Path,
        relative: &Path,
        create: bool,
    ) -> Result<Option<Self>, Error> {
        let (parents, leaf) = names(relative)?;
        refuse_symlink(root)?;
        let mut path = root.to_path_buf();
        let mut dir =
            openat(CWD, root, directory(), Mode::empty()).map_err(|errno| failed(&path, errno))?;
        for name in parents {
            path.push(name);
            dir = match openat(&dir, name, directory(), Mode::empty()) {
                Err(Errno::NOENT) if create => {
                    match mkdirat(&dir, name, Mode::from_raw_mode(0o777)) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(errno) => return Err(failed(&path, errno)),
                    }
                    openat(&dir, name, directory(), Mode::empty())
                }
                Err(Errno::NOENT) => return Ok(None),
                opened => opened,
            }
            .map_err(|errno| refused(&dir, name, &path, errno))?;
        }
        path.push(leaf);
        Ok(Some(Self {
            dir,
            leaf: leaf.to_owned(),
            path,
        }))
    }

    /// The file's text, or nothing when it does not exist yet.
    pub(in crate::writer) fn read(&self) -> Result<Zeroizing<String>, Error> {
        if !self.exists()? {
            return Ok(Zeroizing::default());
        }
        // Not blocking, in case a pipe took the file's place since.
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = openat(&self.dir, &self.leaf, flags, Mode::empty())
            .map_err(|errno| refused(&self.dir, &self.leaf, &self.path, errno))?;
        let stat = fstat(&file).map_err(|errno| failed(&self.path, errno))?;
        self.require_file(FileType::from_raw_mode(stat.st_mode))?;
        let mut text = Zeroizing::new(String::new());
        File::from(file)
            .read_to_string(&mut text)
            .map_err(|source| self.error(source))?;
        Ok(text)
    }

    /// Replaces the file with `bytes` in a new `0600` one. A symlink there
    /// is refused, before and after writing.
    pub(in crate::writer) fn replace(&self, bytes: &[u8]) -> Result<(), Error> {
        self.exists()?;
        let (temp, file) = self.create_temp()?;
        let written = self.fill(&temp, file, bytes);
        if written.is_err() {
            let _ = unlinkat(&self.dir, &temp, AtFlags::empty());
        }
        written
    }

    /// Deletes the regular file: false when there was none.
    pub(in crate::writer) fn remove(&self) -> Result<bool, Error> {
        if !self.exists()? {
            return Ok(false);
        }
        match unlinkat(&self.dir, &self.leaf, AtFlags::empty()) {
            Ok(()) => Ok(true),
            Err(Errno::NOENT) => Ok(false),
            Err(errno) => Err(failed(&self.path, errno)),
        }
    }

    fn fill(&self, temp: &Path, mut file: File, bytes: &[u8]) -> Result<(), Error> {
        // The umask may have taken bits from the mode it was created with.
        fchmod(&file, Mode::RUSR | Mode::WUSR).map_err(|errno| failed(&self.path, errno))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|source| self.error(source))?;
        self.exists()?;
        renameat(&self.dir, temp, &self.dir, &self.leaf).map_err(|errno| failed(&self.path, errno))
    }

    /// A brand-new private file in the directory: `O_EXCL` never opens one
    /// somebody else put there.
    fn create_temp(&self) -> Result<(PathBuf, File), Error> {
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        for _ in 0..TEMP_TRIES {
            let name = temp_name();
            match openat(&self.dir, &name, flags, Mode::RUSR | Mode::WUSR) {
                Ok(file) => return Ok((name, file.into())),
                Err(Errno::EXIST) => {}
                Err(errno) => return Err(failed(&self.path, errno)),
            }
        }
        Err(failed(&self.path, Errno::EXIST))
    }

    /// Whether the file is there, refusing anything but a regular file.
    fn exists(&self) -> Result<bool, Error> {
        match statat(&self.dir, &self.leaf, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => self
                .require_file(FileType::from_raw_mode(stat.st_mode))
                .map(|()| true),
            Err(Errno::NOENT) => Ok(false),
            Err(errno) => Err(failed(&self.path, errno)),
        }
    }

    fn require_file(&self, kind: FileType) -> Result<(), Error> {
        let path = self.path.clone();
        match kind {
            FileType::RegularFile => Ok(()),
            FileType::Symlink => Err(Error::SymlinkRefused { path }),
            _ => Err(Error::NotFile { path }),
        }
    }

    fn error(&self, source: std::io::Error) -> Error {
        Error::Write {
            path: self.path.clone(),
            source,
        }
    }
}

fn directory() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

fn failed(path: &Path, errno: Errno) -> Error {
    Error::Write {
        path: path.to_path_buf(),
        source: errno.into(),
    }
}

/// Why opening `name` in `dir` failed: platforms differ in the error a
/// symlink gives, so look.
fn refused(dir: &OwnedFd, name: &OsStr, path: &Path, errno: Errno) -> Error {
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink => {
            Error::SymlinkRefused {
                path: path.to_path_buf(),
            }
        }
        _ => failed(path, errno),
    }
}
