//! Ignored files that go along: those a person ticked, or, when nobody reads
//! the review, every small one. Their contents never enter Git, script
//! arguments, the review model, or a temporary transfer file.
use super::{
    error::{Error, Result, Step, decode},
    host::Host,
};
use serde::{Deserialize, Serialize};
use sheprd_client::shell_quote;
use std::sync::atomic::AtomicBool;
use zeroize::Zeroizing;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 64;
const MAX_FILE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct File {
    path: String,
    size: usize,
    stamp: [i128; 4],
    #[serde(skip)]
    selected: bool,
}

impl File {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn selected(&self) -> bool {
        self.selected
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Files {
    files: Vec<File>,
    truncated: bool,
    /// Take every small file there is when the move captures them.
    #[serde(skip)]
    small: bool,
}

fn listed(files: &[File]) -> bool {
    files.len() <= MAX_FILES
        && files.iter().all(|file| {
            file.size <= MAX_FILE_BYTES
                && file.path.len() <= 1024
                && !file.path.chars().any(char::is_control)
        })
}

fn script(mode: &str, checkout: &str) -> String {
    format!(
        "exec python3 -IS -c {} {mode} {}\n",
        shell_quote(include_str!("ignored.py")),
        shell_quote(checkout)
    )
}

impl Files {
    /// Every small file, for a move whose person allowed that beforehand.
    /// They are listed when they are copied, and one that changes meanwhile,
    /// or that the destination has already, is left out.
    pub fn small() -> Self {
        Self {
            small: true,
            ..Self::default()
        }
    }

    pub(super) fn takes_small(&self) -> bool {
        self.small
    }

    pub fn scan(from: &Host, checkout: &str, to: &Host, cancelled: &AtomicBool) -> Result<Self> {
        to.query(
            Step::Review,
            "python3 -IS -c 'import os, json, subprocess'\n",
            &[],
            cancelled,
        )?;
        let output = from.query(Step::Review, &script("scan", checkout), &[], cancelled)?;
        let files: Self = serde_json::from_slice(&output).map_err(decode(Step::Review))?;
        if !listed(&files.files) {
            return Err(Error::IgnoredFiles);
        }
        Ok(files)
    }

    pub fn entries(&self) -> &[File] {
        &self.files
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn selected_bytes(&self) -> usize {
        self.files
            .iter()
            .filter(|f| f.selected)
            .map(|f| f.size)
            .sum()
    }

    pub fn over_limit(&self) -> bool {
        self.selected_bytes() > MAX_BYTES
    }

    pub fn toggle(&mut self, index: usize) {
        if let Some(file) = self.files.get_mut(index) {
            file.selected = !file.selected;
        }
    }

    pub(super) fn capture(
        &self,
        host: &Host,
        checkout: &str,
        cancelled: &AtomicBool,
    ) -> Result<Option<Transfer>> {
        if self.small {
            return gather(host, checkout, cancelled);
        }
        let selected: Vec<_> = self.files.iter().filter(|f| f.selected).collect();
        if selected.is_empty() {
            return Ok(None);
        }
        if self.over_limit() {
            return Err(Error::IgnoredFiles);
        }
        let mut header = serde_json::to_vec(&selected).map_err(decode(Step::Capture))?;
        header.push(b'\n');
        let data = Zeroizing::new(host.query(
            Step::Capture,
            &script("capture", checkout),
            &header,
            cancelled,
        )?);
        if data.len() != self.selected_bytes() {
            return Err(Error::IgnoredFiles);
        }
        Ok(Some(Transfer {
            header,
            data,
            files: selected.len(),
            fill: false,
        }))
    }
}

/// Reads every small file at once: a header that lists them, then their
/// contents.
fn gather(host: &Host, checkout: &str, cancelled: &AtomicBool) -> Result<Option<Transfer>> {
    let mut data =
        Zeroizing::new(host.query(Step::Capture, &script("gather", checkout), &[], cancelled)?);
    let end = data
        .iter()
        .position(|&byte| byte == b'\n')
        .ok_or(Error::IgnoredFiles)?;
    let header: Vec<u8> = data.drain(..=end).collect();
    let files: Vec<File> = serde_json::from_slice(&header).map_err(decode(Step::Capture))?;
    // Listed first, which bounds the sum.
    let whole = listed(&files) && files.iter().map(|file| file.size).sum::<usize>() == data.len();
    if !whole || data.len() > MAX_BYTES {
        return Err(Error::IgnoredFiles);
    }
    Ok((!files.is_empty()).then_some(Transfer {
        header,
        data,
        files: files.len(),
        fill: true,
    }))
}

pub(super) struct Transfer {
    header: Vec<u8>,
    data: Zeroizing<Vec<u8>>,
    files: usize,
    /// Leave out what cannot be added, rather than fail.
    fill: bool,
}

impl Transfer {
    pub(super) fn fills(&self) -> bool {
        self.fill
    }

    /// How many files it added.
    pub(super) fn install(
        self,
        host: &Host,
        checkout: &str,
        cancelled: &AtomicBool,
    ) -> Result<usize> {
        use std::io::Read;
        let mut added = Vec::new();
        host.run(
            Step::Restore,
            &script(if self.fill { "fill" } else { "install" }, checkout),
            self.header.as_slice().chain(self.data.as_slice()),
            &mut added,
            sheprd_client::ScriptLimits {
                output: if self.fill { 16 } else { 0 },
                idle: Host::QUERY_IDLE,
            },
            cancelled,
        )?;
        if !self.fill {
            return Ok(self.files);
        }
        let added: usize = serde_json::from_slice(&added).map_err(decode(Step::Restore))?;
        Ok(added.min(self.files))
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_client::ConnectTarget;
    use std::{fs, os::unix::fs::symlink};

    /// Nobody chose them, so whatever cannot go is left out and the rest goes.
    #[test]
    fn small_files_fill_in_what_is_missing() {
        let temp = tempfile::tempdir().unwrap();
        let (from, to) = (temp.path().join("from"), temp.path().join("to"));
        for (root, rules) in [
            (
                &from,
                ".env*\n*.key\nlinked/a.key\nlocal.toml\nbuild/\nbig.bin\n",
            ),
            (&to, ".env*\n*.key\n"),
        ] {
            assert!(
                sheprd_client::new_command("git")
                    .args(["init", "-q"])
                    .arg(root)
                    .status()
                    .unwrap()
                    .success()
            );
            fs::write(root.join(".gitignore"), rules).unwrap();
        }
        fs::create_dir(from.join("linked")).unwrap();
        fs::write(from.join("linked/tracked"), "").unwrap();
        fs::write(from.join("linked/a.key"), "never outside").unwrap();
        fs::write(from.join(".env"), b"A=1\n\0\xff").unwrap();
        fs::write(from.join(".env.local"), "").unwrap();
        fs::write(from.join("there.key"), "new").unwrap();
        fs::write(from.join("local.toml"), "Git there would stage it").unwrap();
        fs::write(from.join("big.bin"), vec![0; MAX_FILE_BYTES + 1]).unwrap();
        fs::create_dir(from.join("build")).unwrap();
        fs::write(from.join("build/out"), "cache").unwrap();
        fs::write(to.join("there.key"), "keep").unwrap();
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        symlink(&outside, to.join("linked")).unwrap();

        let mut host = Host::new(&ConnectTarget::Local).unwrap();
        host.env
            .push(("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()));
        let cancelled = AtomicBool::new(false);
        let copy = || {
            Files::small()
                .capture(&host, from.to_str().unwrap(), &cancelled)
                .unwrap()
                .unwrap()
                .install(&host, to.to_str().unwrap(), &cancelled)
                .unwrap()
        };
        assert_eq!(copy(), 2);
        assert_eq!(fs::read(to.join(".env")).unwrap(), b"A=1\n\0\xff");
        assert_eq!(fs::read(to.join(".env.local")).unwrap(), b"");
        assert_eq!(fs::read(to.join("there.key")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        for left in ["local.toml", "big.bin", "build"] {
            assert!(!to.join(left).exists(), "{left}");
        }
        assert_eq!(copy(), 0, "none is replaced");
    }

    #[test]
    fn small_files_stop_at_the_limit_of_a_move() {
        let temp = tempfile::tempdir().unwrap();
        assert!(
            sheprd_client::new_command("git")
                .args(["init", "-q"])
                .arg(temp.path())
                .status()
                .unwrap()
                .success()
        );
        let host = Host::new(&ConnectTarget::Local).unwrap();
        let cancelled = AtomicBool::new(false);
        let capture = || {
            Files::small()
                .capture(&host, temp.path().to_str().unwrap(), &cancelled)
                .unwrap()
        };
        assert!(capture().is_none(), "there is nothing to take");
        fs::write(temp.path().join(".gitignore"), "*.dat\n").unwrap();
        for index in 0..10 {
            fs::write(
                temp.path().join(format!("{index}.dat")),
                vec![0; MAX_FILE_BYTES],
            )
            .unwrap();
        }
        let taken = capture().unwrap();
        assert_eq!((taken.files, taken.data.len()), (8, MAX_BYTES));
    }

    #[test]
    fn selected_files_cannot_overwrite_escape_or_go_stale() {
        let temp = tempfile::tempdir().unwrap();
        let from = temp.path().join("source's checkout");
        let to = temp.path().join("destination");
        for root in [&from, &to] {
            assert!(
                sheprd_client::new_command("git")
                    .args(["init", "-q"])
                    .arg(root)
                    .status()
                    .unwrap()
                    .success()
            );
            fs::write(root.join(".gitignore"), ".env\nconfig/master.key\n").unwrap();
        }
        fs::write(from.join(".env"), "example").unwrap();
        fs::create_dir(from.join("config")).unwrap();
        fs::write(from.join("config/master.key"), "dummy").unwrap();
        let mut host = Host::new(&ConnectTarget::Local).unwrap();
        host.env
            .push(("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()));
        let cancelled = AtomicBool::new(false);
        let from_path = from.to_str().unwrap();
        let to_path = to.to_str().unwrap();
        let mut files = Files::scan(&host, from_path, &host, &cancelled).unwrap();
        assert_eq!(files.entries().len(), 2);
        assert!(
            files
                .capture(&host, from_path, &cancelled)
                .unwrap()
                .is_none()
        );
        files.toggle(0);
        files.toggle(1);
        let copy = || {
            files
                .capture(&host, from_path, &cancelled)
                .unwrap()
                .unwrap()
                .install(&host, to_path, &cancelled)
        };
        symlink(temp.path(), to.join("config")).unwrap();
        assert!(copy().is_err());
        assert!(!temp.path().join("master.key").exists());
        assert!(!to.join(".env").exists());
        fs::remove_file(to.join("config")).unwrap();
        fs::create_dir(to.join("config")).unwrap();
        let existing = to.join("config/master.key");
        fs::write(&existing, "keep").unwrap();
        assert!(copy().is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
        assert!(!to.join(".env").exists());
        fs::remove_file(&existing).unwrap();
        copy().unwrap();
        assert_eq!(fs::read(existing).unwrap(), b"dummy");
        assert_eq!(fs::read(to.join(".env")).unwrap(), b"example");
        fs::write(from.join(".env"), "different").unwrap();
        assert!(files.capture(&host, from_path, &cancelled).is_err());
    }
}
