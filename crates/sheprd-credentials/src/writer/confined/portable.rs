//! A file's place under a root, by path, where the standard library has no
//! handle-relative calls. Every component is checked again right before
//! each step that writes.

use super::{Error, TEMP_TRIES, names, refuse_symlink, temp_name};
use std::{
    fs,
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

/// One file under a root, and every directory between them.
pub(in crate::writer) struct Place {
    /// The root, then each directory down to the file's own.
    dirs: Vec<PathBuf>,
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
        let mut current = root.to_path_buf();
        let mut dirs = vec![current.clone()];
        for name in parents {
            current.push(name);
            refuse_symlink(&current)?;
            if create {
                match fs::create_dir(&current) {
                    Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                        return Err(failed(&current, error));
                    }
                    _ => {}
                }
            } else if !current.exists() {
                return Ok(None);
            }
            dirs.push(current.clone());
        }
        let place = Self {
            dirs,
            path: current.join(leaf),
        };
        place.check()?;
        Ok(Some(place))
    }

    /// The file's text, or nothing when it does not exist yet.
    pub(in crate::writer) fn read(&self) -> Result<Zeroizing<String>, Error> {
        self.check()?;
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(Zeroizing::new(text)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Zeroizing::default()),
            Err(error) => Err(failed(&self.path, error)),
        }
    }

    /// Replaces the file with `bytes` in a new one.
    pub(in crate::writer) fn replace(&self, bytes: &[u8]) -> Result<(), Error> {
        self.check()?;
        let (temp, mut file) = self.create_temp()?;
        let written = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| failed(&self.path, error))
            .and_then(|()| {
                drop(file);
                self.check()?;
                fs::rename(&temp, &self.path).map_err(|error| failed(&self.path, error))
            });
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }

    /// Deletes the regular file: false when there was none.
    pub(in crate::writer) fn remove(&self) -> Result<bool, Error> {
        self.check()?;
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(failed(&self.path, error)),
        }
    }

    /// Refuses a symlink anywhere on the path, and anything but a regular
    /// file at its end.
    fn check(&self) -> Result<(), Error> {
        for dir in &self.dirs {
            refuse_symlink(dir)?;
        }
        refuse_symlink(&self.path)?;
        match fs::symlink_metadata(&self.path) {
            Ok(meta) if !meta.is_file() => Err(Error::NotFile {
                path: self.path.clone(),
            }),
            _ => Ok(()),
        }
    }

    fn create_temp(&self) -> Result<(PathBuf, fs::File), Error> {
        let parent = self.path.parent().ok_or(Error::InvalidDestination)?;
        for _ in 0..TEMP_TRIES {
            let path = parent.join(temp_name());
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => return Ok((path, file)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(failed(&self.path, error)),
            }
        }
        Err(failed(&self.path, ErrorKind::AlreadyExists.into()))
    }
}

fn failed(path: &Path, source: std::io::Error) -> Error {
    Error::Write {
        path: path.to_path_buf(),
        source,
    }
}
