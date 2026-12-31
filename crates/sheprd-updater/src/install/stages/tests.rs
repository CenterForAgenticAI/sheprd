use super::{
    super::{Mode, Request},
    *,
};
use std::os::unix::fs::{PermissionsExt as _, symlink};

const DONE: &str = "Update installed and restart process spawned.";

struct Folder {
    _root: tempfile::TempDir,
    path: PathBuf,
    installation: Installation,
}

impl Folder {
    fn new() -> anyhow::Result<Self> {
        let root = tempfile::tempdir()?;
        let path = root.path().canonicalize()?;
        let destination = path.join("Sheprd VM.app");
        fs::create_dir(&destination)?;
        let uid = fs::metadata(&path)?.uid();
        Ok(Self {
            _root: root,
            installation: Installation {
                product: Product::Vm,
                mode: Mode::Mac,
                executable: destination.join("Contents/MacOS/sheprd-vm-menubar"),
                destination,
                uid,
            },
            path,
        })
    }

    /// What an update of the family with `schema` leaves.
    fn stage(
        &self,
        name: &str,
        schema: u32,
        result: Option<&str>,
        backup: bool,
    ) -> anyhow::Result<PathBuf> {
        let stage = self.path.join(format!("{PREFIX}{name}"));
        fs::create_dir(&stage)?;
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o700))?;
        let request = Request {
            current_version: "20260920.1".into(),
            version: "20260920.2".into(),
            manifest: serde_json::to_vec(&serde_json::json!({ "schema": schema }))?,
            signature: Vec::new(),
            args: Vec::new(),
            cwd: Vec::new(),
            token: vec![0; 32],
        };
        private(&stage.join("request.json"), &serde_json::to_vec(&request)?)?;
        if let Some(result) = result {
            private(&stage.join(RESULT), result.as_bytes())?;
        }
        if backup {
            let program = stage.join(BACKUP).join("Contents/MacOS/sheprd-vm");
            fs::create_dir_all(program.parent().unwrap_or(&stage))?;
            private(&program, b"old")?;
        }
        Ok(stage)
    }

    fn clear(&self, unused: impl FnMut(&[PathBuf]) -> bool) {
        remove_old_with(&self.installation, &AtomicBool::new(false), unused);
    }
}

fn private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    fs::write(path, bytes)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[test]
fn a_finished_update_and_an_abandoned_download_go() -> anyhow::Result<()> {
    let folder = Folder::new()?;
    let gone = [
        folder.stage("done", 7, Some(DONE), true)?,
        folder.stage("quit-while-downloading", 7, None, false)?,
        folder.stage("quit-while-ready", 7, Some("Helper armed; no more"), false)?,
    ];
    folder.clear(|_| true);
    for stage in gone {
        assert!(!stage.exists(), "{} stayed", stage.display());
    }
    assert!(folder.installation.destination.is_dir());
    Ok(())
}

#[test]
fn what_may_be_needed_or_is_not_ours_stays() -> anyhow::Result<()> {
    let folder = Folder::new()?;
    let mut kept = vec![
        // The desktop app's, whose recovery copy is the person's to remove.
        folder.stage("desktop", 1, Some(DONE), true)?,
        folder.stage(
            "failed",
            7,
            Some("Update installation or restart failed."),
            true,
        )?,
        folder.stage("cut-off", 7, Some("Helper armed; no more"), true)?,
        folder.stage("no-word", 7, None, true)?,
    ];
    let open = folder.stage("others-may-read", 7, Some(DONE), true)?;
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755))?;
    let unsigned = folder.stage("no-request", 7, Some(DONE), true)?;
    fs::remove_file(unsigned.join("request.json"))?;
    let named = folder.stage("renamed", 7, Some(DONE), true)?;
    let other = folder.path.join("My backup");
    fs::rename(named, &other)?;
    kept.extend([open, unsigned, other]);
    folder.clear(|_| true);
    for stage in kept {
        assert!(stage.is_dir(), "{} was removed", stage.display());
    }
    Ok(())
}

#[test]
fn a_version_still_in_use_stays() -> anyhow::Result<()> {
    let folder = Folder::new()?;
    let stage = folder.stage("done", 7, Some(DONE), true)?;
    let program = stage.join(BACKUP).join("Contents/MacOS/sheprd-vm");
    let mut asked = Vec::new();
    folder.clear(|files| {
        asked = files.to_vec();
        false
    });
    assert!(program.is_file());
    assert!(asked.contains(&program), "{asked:?}");
    Ok(())
}

#[test]
fn links_are_never_followed() -> anyhow::Result<()> {
    let folder = Folder::new()?;
    // A stage elsewhere, reached by a link with a stage's name.
    let elsewhere = Folder::new()?;
    let real = elsewhere.stage("done", 7, Some(DONE), true)?;
    symlink(&real, folder.path.join(format!("{PREFIX}link")))?;
    // And a link inside a stage that does go.
    let stage = folder.stage("done", 7, Some(DONE), true)?;
    let precious = folder.path.join("precious");
    fs::create_dir(&precious)?;
    fs::write(precious.join("file"), b"kept")?;
    symlink(&precious, stage.join(BACKUP).join("link"))?;

    folder.clear(|files| {
        assert!(!files.iter().any(|file| file.ends_with("link/file")));
        true
    });
    assert!(!stage.exists());
    assert_eq!(fs::read(precious.join("file"))?, b"kept");
    assert!(real.join(BACKUP).is_dir());
    Ok(())
}

#[test]
fn only_a_plain_answer_frees_a_version() {
    assert!(only("42\n", 42));
    // Someone else has it open, or `lsof` did not even see this program.
    for said in ["42\n7\n", "7\n", "", "\n", "42\nlsof: trouble\n"] {
        assert!(!only(said, 42), "{said:?}");
    }
    assert_eq!(holders(Command::new("/nonexistent/lsof")), None);
}

/// Against the `lsof` of the system, where it is the one the app uses.
#[cfg(target_os = "macos")]
#[test]
fn an_open_file_is_seen() -> anyhow::Result<()> {
    let folder = Folder::new()?;
    let stage = folder.stage("done", 7, Some(DONE), true)?;
    let files = files_in(&stage).unwrap_or_default();
    let own = std::env::current_exe()?;
    let mut reader = Command::new("/usr/bin/tail")
        .args(["-n", "1", "-f"])
        .arg(stage.join(BACKUP).join("Contents/MacOS/sheprd-vm"))
        .stdout(Stdio::piped())
        .spawn()?;
    // Its first output shows that it has the file open.
    let mut byte = [0];
    let read = reader
        .stdout
        .as_mut()
        .map(|out| std::io::Read::read_exact(out, &mut byte));
    let while_open = unused(&own, &files);
    super::super::kill(&mut reader);
    read.transpose()?;
    assert!(!while_open);
    Ok(())
}
