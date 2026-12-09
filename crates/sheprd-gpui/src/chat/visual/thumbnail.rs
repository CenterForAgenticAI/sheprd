//! Small local attachment previews, generated off the UI thread by macOS
//! Quick Look or Linux PDF/video tools. Other platforms keep the file card's
//! generic icon. Results (including failures) share the chat's bounded visual
//! cache and worker slots.

use crate::{
    chat::visual::{self, Drawn},
    window::FileLink,
};
use std::{path::Path, sync::Arc};

mod error;
#[cfg(target_os = "linux")]
mod linux;
pub(crate) use error::Error;

const PDF_EXTENSIONS: &[&str] = &["pdf"];
const VIDEO_EXTENSIONS: &[&str] = &[
    // keep-sorted start
    "avi", "m4v", "mkv", "mov", "mp4", "webm",
    // keep-sorted end
];

#[cfg(any(target_os = "macos", target_os = "linux"))]
const MAX_BYTES: u64 = 2 * 1024 * 1024;
#[cfg(any(target_os = "macos", target_os = "linux"))]
const MAX_SIDE: u32 = 256;
#[cfg(any(target_os = "macos", target_os = "linux"))]
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

#[cfg(any(test, target_os = "linux"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Pdf,
    Video,
}

#[cfg(any(test, target_os = "linux"))]
pub(super) fn kind(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?;
    if PDF_EXTENSIONS
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
    {
        return Some(Kind::Pdf);
    }
    VIDEO_EXTENSIONS
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        .then_some(Kind::Video)
}

/// Only passive document/media formats enter thumbnail generation. Check both
/// the printed name and the resolved target, so a renamed symlink cannot select
/// another file's thumbnail provider.
pub(crate) fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            PDF_EXTENSIONS
                .iter()
                .chain(VIDEO_EXTENSIONS)
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
}

/// A file version and its image or failure. Unchanged files reuse the same
/// allocation, so a metadata check neither regenerates nor evicts a texture.
#[derive(Clone)]
pub(crate) struct Preview {
    version: Option<Version>,
    pub(super) image: Arc<visual::Result<Drawn>>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Clone, PartialEq, Eq)]
struct Version {
    path: std::path::PathBuf,
    length: u64,
    modified: Option<std::time::SystemTime>,
    changed: (i64, i64),
    inode: u64,
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
type Version = ();

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn version(file: &FileLink) -> Option<Version> {
    use std::os::unix::fs::MetadataExt;
    let path = file.thumbnail_path().filter(|path| supported(path))?;
    let metadata = std::fs::metadata(&path).ok()?;
    Some(Version {
        path,
        length: metadata.len(),
        modified: metadata.modified().ok(),
        changed: (metadata.ctime(), metadata.ctime_nsec()),
        inode: metadata.ino(),
    })
}

/// Runs only on a visual worker. Recheck failed previews too, so a missing
/// file that the agent finishes writing can acquire its thumbnail later.
pub(super) fn refresh(file: &FileLink, previous: Option<Preview>) -> Preview {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let version = version(file);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let version = {
        let _ = file;
        None
    };
    if let Some(previous) = previous.filter(|previous| previous.version == version) {
        return previous;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let image = version
        .as_ref()
        .ok_or_else(|| visual::Error::from(Error::Unavailable))
        .and_then(|version| {
            visual::decode_bytes(generate(&version.path)?, image::ImageFormat::Png, false)
        });
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let image = Err(Error::Unavailable.into());
    Preview {
        version,
        image: Arc::new(image),
    }
}

#[cfg(test)]
fn draw(file: &FileLink) -> visual::Result<Drawn> {
    let preview = refresh(file, None);
    match Arc::try_unwrap(preview.image) {
        Ok(image) => image,
        Err(_) => Err(Error::Unavailable.into()),
    }
}

#[cfg(target_os = "macos")]
fn generate(path: &Path) -> Result<Vec<u8>, Error> {
    use std::process::Stdio;
    let directory = tempfile::Builder::new()
        .prefix("sheprd-thumbnail-")
        .tempdir()?;
    // Absolute executable and separate arguments: attachment names never
    // become shell code. -o suppresses Quick Look's UI entirely.
    let mut child = sheprd_client::new_command("/usr/bin/qlmanage")
        .args(["-t", "-s", "256", "-o"])
        .arg(directory.path())
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    wait(&mut child, TIMEOUT)?;
    let mut name = path.file_name().ok_or(Error::Unavailable)?.to_os_string();
    name.push(".png");
    read(&directory.path().join(name))
}

#[cfg(target_os = "linux")]
fn generate(path: &Path) -> Result<Vec<u8>, Error> {
    linux::generate(path)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn wait(child: &mut std::process::Child, timeout: std::time::Duration) -> Result<(), Error> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + timeout;
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err(Error::Unavailable)
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            Ok(None) => break Err(Error::Limit),
            Err(error) => break Err(Error::Io(error)),
        }
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn read_bounded_bytes(path: &Path) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    let output = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    output.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Limit);
    }
    Ok(bytes)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn read(path: &Path) -> Result<Vec<u8>, Error> {
    let bytes = read_bounded_bytes(path)?;
    let (width, height) =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png)
            .into_dimensions()?;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::Limit);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
