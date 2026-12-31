//! Saving full-size captures of a running VM to disk as lossless PNGs.
//!
//! File naming, directory fallback, and collision-free creation are plain
//! cross-platform logic so tests cover them without a window or VM.

use chrono::{DateTime, TimeZone};
use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

/// Maximum numbered suffix tried when multiple captures land in the same
/// second (`name 2026-12-28 at 14.30.05 (2).png`, ...).
const MAX_SUFFIX: u32 = 99;

/// A saved full-size capture, ready to copy to the pasteboard and report in a
/// toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedCapture {
    pub path: PathBuf,
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

/// Failures when encoding or saving a full-size VM capture.
#[derive(Debug)]
pub enum CaptureError {
    /// The screen could not be rendered into pixels.
    Render,
    /// Pixel buffer dimensions did not match the reported frame size.
    Dimensions,
    /// Lossless PNG encoding failed.
    Encode(String),
    /// Could not create or write the capture file on disk.
    Write { path: PathBuf, source: io::Error },
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Render => write!(f, "could not read the machine's screen"),
            Self::Dimensions => write!(f, "screen frame had unexpected dimensions"),
            Self::Encode(detail) => write!(f, "could not encode PNG: {detail}"),
            Self::Write { path, source } => {
                write!(f, "could not save {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Keeps only safe filename characters from a machine name.
pub fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|ch| ch == '.' || ch == '-');
    if trimmed.is_empty() {
        "vm".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Formats a macOS-style capture filename stem:
/// `vm-film 2026-12-28 at 14.30.05`.
pub fn capture_stem<Tz: TimeZone>(machine: &str, at: &DateTime<Tz>) -> String
where
    Tz::Offset: fmt::Display,
{
    format!(
        "{} {}",
        sanitize_name(machine),
        at.format("%Y-%m-%d at %H.%M.%S")
    )
}

/// Resolves an optional configured screenshot folder (supporting leading `~/`),
/// falling back to `Desktop` under `home`, then `home`, then `fallback`.
pub fn resolve_directory(
    configured: Option<&str>,
    home: Option<&Path>,
    fallback: &Path,
) -> PathBuf {
    if let Some(raw) = configured.map(str::trim).filter(|raw| !raw.is_empty()) {
        let candidate = expand_tilde(raw, home);
        if candidate.is_dir() {
            return candidate;
        }
    }
    if let Some(home) = home {
        let desktop = home.join("Desktop");
        if desktop.is_dir() {
            return desktop;
        }
        if home.is_dir() {
            return home.to_path_buf();
        }
    }
    fallback.to_path_buf()
}

fn expand_tilde(raw: &str, home: Option<&Path>) -> PathBuf {
    if raw == "~"
        && let Some(home) = home
    {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = home
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

/// Default folder where captures are saved on this machine.
pub fn default_directory() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let configured = crate::macos::screencapture_location();
    #[cfg(not(target_os = "macos"))]
    let configured: Option<String> = None;
    resolve_directory(
        configured.as_deref(),
        home.as_deref(),
        &std::env::temp_dir(),
    )
}

/// Creates a new PNG file under `dir` using `stem`, appending ` (2)`, ` (3)`,
/// ... if a file already exists, and writes `png` to it.
pub fn write_unique_png(
    dir: &Path,
    stem: &str,
    png: &[u8],
) -> Result<(PathBuf, String), CaptureError> {
    for suffix in 1..=MAX_SUFFIX {
        let file_name = if suffix == 1 {
            format!("{stem}.png")
        } else {
            format!("{stem} ({suffix}).png")
        };
        let path = dir.join(&file_name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                write_new_file(&path, file, |f| write_all_and_flush(f, png))?;
                return Ok((path, file_name));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(CaptureError::Write { path, source }),
        }
    }
    let path = dir.join(format!("{stem} ({MAX_SUFFIX}).png"));
    Err(CaptureError::Write {
        path,
        source: io::Error::new(
            io::ErrorKind::AlreadyExists,
            "too many captures in the same second",
        ),
    })
}

/// Runs `write` on a newly created file; on error, closes and removes the
/// partial file while preserving the original I/O error.
fn write_new_file(
    path: &Path,
    mut file: File,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), CaptureError> {
    if let Err(source) = write(&mut file) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(CaptureError::Write {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn write_all_and_flush(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.flush()
}

/// Encodes packed top-down RGB8 pixels as a lossless PNG.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn encode_rgb_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, CaptureError> {
    use image::{ColorType, ImageEncoder as _, codecs::png::PngEncoder};
    let expected = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|px| px.checked_mul(3));
    if expected != Some(rgb.len()) || width == 0 || height == 0 {
        return Err(CaptureError::Dimensions);
    }
    let mut png = Vec::new();
    let encoder = PngEncoder::new(&mut png);
    encoder
        .write_image(rgb, width, height, ColorType::Rgb8.into())
        .map_err(|error| CaptureError::Encode(error.to_string()))?;
    Ok(png)
}

/// A machine's whole screen, packed top-down as RGB8.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Saves what `read` gives as a full-size lossless PNG in `dir` (or the
/// user's screenshot folder when `dir` is `None`). Safe to run on a background
/// thread.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn save_capture(
    machine: &str,
    read: impl FnOnce() -> Option<Pixels>,
    dir: Option<&Path>,
) -> Result<SavedCapture, CaptureError> {
    let captured = read().ok_or(CaptureError::Render)?;
    let png = encode_rgb_png(captured.width, captured.height, &captured.rgb)?;
    let target_dir = dir.map_or_else(default_directory, Path::to_path_buf);
    let stem = capture_stem(machine, &chrono::Local::now());
    let (path, file_name) = write_unique_png(&target_dir, &stem, &png)?;
    Ok(SavedCapture {
        path,
        file_name,
        width: captured.width,
        height: captured.height,
        png,
    })
}

#[cfg(test)]
mod tests;
