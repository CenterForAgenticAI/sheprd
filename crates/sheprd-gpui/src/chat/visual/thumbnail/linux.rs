//! Off-thread PDF and video thumbnail generation on Linux via standard host
//! tools (`pdftoppm`/`gs` for PDFs, `ffmpegthumbnailer`/`ffmpeg` for videos).

use super::{Error, Kind, MAX_BYTES, MAX_SIDE, TIMEOUT, kind, read, read_bounded_bytes, wait};
use crate::chat::visual;
use std::{
    ffi::OsString,
    io::{Cursor, ErrorKind},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    time::Instant,
};

pub(super) mod container;
use container::VideoInspection;

const FFMPEG_SCALE: &str = "scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease";
/// Single-allocation cap for `ffmpeg` (`128 MiB`, matching `visual::MAX_DECODE_BYTES`).
const FFMPEG_MAX_ALLOC: &str = "134217728";
/// Decoded pixel cap for `ffmpeg` (`8192 × 8192`, matching `visual::MAX_IMAGE_SIDE²`).
const FFMPEG_MAX_PIXELS: &str = "67108864";
/// Child virtual address-space cap (`1 GiB`) applied via `prlimit` alongside
/// `MALLOC_ARENA_MAX=2` so a crafted decoder bomb fails with `ENOMEM` rather
/// than exhausting host memory.
const CHILD_MAX_ADDRESS_SPACE: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CommandSpec {
    pub(super) program: &'static str,
    pub(super) args: Vec<OsString>,
    pub(super) output: PathBuf,
    pub(super) resize_output: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plan {
    Pdf,
    /// Video container track dimensions were verified within `MAX_IMAGE_SIDE`:
    /// try `ffmpegthumbnailer` first, then capped `ffmpeg`.
    VideoBounded,
    /// Valid video container whose track dimensions could not be verified:
    /// skip uncapped `ffmpegthumbnailer` and use capped `ffmpeg` only.
    VideoCappedOnly,
}

#[derive(Debug)]
pub(super) enum Attempt {
    Produced(Vec<u8>),
    MissingTool,
    Failed(Error),
}

pub(super) fn generate(path: &Path) -> Result<Vec<u8>, Error> {
    if !path.is_absolute() {
        return Err(Error::Unavailable);
    }
    let plan = match kind(path).ok_or(Error::Unavailable)? {
        Kind::Pdf => {
            if !container::has_valid_pdf_header(path) {
                return Err(Error::Unavailable);
            }
            Plan::Pdf
        }
        Kind::Video => match container::inspect_video(path) {
            VideoInspection::Bounded => Plan::VideoBounded,
            VideoInspection::UnknownDimensions => Plan::VideoCappedOnly,
            VideoInspection::InvalidHeader => return Err(Error::Unavailable),
            VideoInspection::Oversized => return Err(Error::Limit),
        },
    };
    let directory = tempfile::Builder::new()
        .prefix("sheprd-thumbnail-")
        .tempdir()?;
    let deadline = Instant::now() + TIMEOUT;
    generate_with(plan, path, directory.path(), |spec| {
        run_command(spec, deadline)
    })
}

pub(super) fn generate_with(
    plan: Plan,
    path: &Path,
    output_dir: &Path,
    mut run: impl FnMut(&CommandSpec) -> Attempt,
) -> Result<Vec<u8>, Error> {
    // Callers pass canonical absolute paths from `FileLink::thumbnail_path`;
    // refuse relative inputs so no filename can be parsed as a flag or URL.
    if !path.is_absolute() {
        return Err(Error::Unavailable);
    }
    match plan {
        Plan::Pdf => {
            let pdftoppm = pdftoppm_command(path, output_dir);
            match run(&pdftoppm) {
                Attempt::Produced(bytes) => Ok(bytes),
                Attempt::MissingTool => {
                    let gs = gs_command(path, output_dir);
                    match run(&gs) {
                        Attempt::Produced(bytes) => Ok(bytes),
                        Attempt::MissingTool => Err(Error::Unavailable),
                        Attempt::Failed(error) => Err(error),
                    }
                }
                Attempt::Failed(error) => Err(error),
            }
        }
        Plan::VideoBounded | Plan::VideoCappedOnly => {
            let first_error = if plan == Plan::VideoBounded {
                let thumbnailer = ffmpegthumbnailer_command(path, output_dir);
                match run(&thumbnailer) {
                    Attempt::Produced(bytes) => return Ok(bytes),
                    Attempt::MissingTool => None,
                    Attempt::Failed(Error::Limit) => return Err(Error::Limit),
                    Attempt::Failed(error) => Some(error),
                }
            } else {
                None
            };
            let first_frame = ffmpeg_command(path, output_dir, "00:00:01", "ffmpeg-1s.png");
            match run(&first_frame) {
                Attempt::Produced(bytes) => Ok(bytes),
                Attempt::MissingTool => Err(first_error.unwrap_or(Error::Unavailable)),
                Attempt::Failed(Error::Limit) => Err(Error::Limit),
                Attempt::Failed(_) => {
                    let fallback_frame =
                        ffmpeg_command(path, output_dir, "00:00:00", "ffmpeg-0s.png");
                    match run(&fallback_frame) {
                        Attempt::Produced(bytes) => Ok(bytes),
                        Attempt::MissingTool => Err(first_error.unwrap_or(Error::Unavailable)),
                        Attempt::Failed(error) => Err(error),
                    }
                }
            }
        }
    }
}

pub(super) fn pdftoppm_command(path: &Path, output_dir: &Path) -> CommandSpec {
    let prefix = output_dir.join("pdftoppm");
    let output = output_dir.join("pdftoppm.png");
    CommandSpec {
        program: "pdftoppm",
        args: vec![
            OsString::from("-png"),
            OsString::from("-singlefile"),
            OsString::from("-f"),
            OsString::from("1"),
            OsString::from("-l"),
            OsString::from("1"),
            OsString::from("-scale-to"),
            OsString::from("256"),
            OsString::from("--"),
            path.as_os_str().to_owned(),
            prefix.into_os_string(),
        ],
        output,
        resize_output: false,
    }
}

pub(super) fn gs_command(path: &Path, output_dir: &Path) -> CommandSpec {
    let output = output_dir.join("gs.png");
    let mut output_arg = OsString::from("-sOutputFile=");
    output_arg.push(output.as_os_str());
    CommandSpec {
        program: "gs",
        args: vec![
            OsString::from("-dSAFER"),
            OsString::from("-dBATCH"),
            OsString::from("-dNOPAUSE"),
            OsString::from("-sDEVICE=png16m"),
            OsString::from("-dFirstPage=1"),
            OsString::from("-dLastPage=1"),
            OsString::from("-r72"),
            // Fit directly into a 256×256 raster so large or scanned PDFs do
            // not allocate huge bitmaps or trip the 2 MiB output cap.
            OsString::from("-dPDFFitPage"),
            OsString::from("-g256x256"),
            output_arg,
            OsString::from("-f"),
            path.as_os_str().to_owned(),
        ],
        output,
        resize_output: true,
    }
}

pub(super) fn ffmpegthumbnailer_command(path: &Path, output_dir: &Path) -> CommandSpec {
    let output = output_dir.join("ffmpegthumbnailer.png");
    CommandSpec {
        program: "ffmpegthumbnailer",
        args: vec![
            OsString::from("-i"),
            path.as_os_str().to_owned(),
            OsString::from("-o"),
            output.as_os_str().to_owned(),
            OsString::from("-s"),
            OsString::from("256"),
            OsString::from("-c"),
            OsString::from("png"),
        ],
        output,
        resize_output: false,
    }
}

pub(super) fn ffmpeg_command(
    path: &Path,
    output_dir: &Path,
    seek: &str,
    output_name: &str,
) -> CommandSpec {
    let output = output_dir.join(output_name);
    CommandSpec {
        program: "ffmpeg",
        args: vec![
            OsString::from("-y"),
            OsString::from("-v"),
            OsString::from("error"),
            // Cap single allocations and decoded frame dimensions before
            // libavcodec allocates frame buffers, and restrict input probing
            // strictly to local files.
            OsString::from("-max_alloc"),
            OsString::from(FFMPEG_MAX_ALLOC),
            OsString::from("-protocol_whitelist"),
            OsString::from("file"),
            OsString::from("-threads"),
            OsString::from("1"),
            OsString::from("-max_pixels"),
            OsString::from(FFMPEG_MAX_PIXELS),
            OsString::from("-ss"),
            OsString::from(seek),
            OsString::from("-i"),
            path.as_os_str().to_owned(),
            OsString::from("-frames:v"),
            OsString::from("1"),
            OsString::from("-vf"),
            OsString::from(FFMPEG_SCALE),
            output.as_os_str().to_owned(),
        ],
        output,
        resize_output: false,
    }
}

fn apply_memory_limit(child: &Child) {
    use rustix::process::{Pid, Resource, Rlimit, getrlimit, prlimit};
    let Ok(raw_pid) = i32::try_from(child.id()) else {
        return;
    };
    let Some(pid) = Pid::from_raw(raw_pid) else {
        return;
    };
    let inherited = getrlimit(Resource::As);
    let cap = |existing: Option<u64>| {
        Some(existing.map_or(CHILD_MAX_ADDRESS_SPACE, |limit| {
            limit.min(CHILD_MAX_ADDRESS_SPACE)
        }))
    };
    let limit = Rlimit {
        current: cap(inherited.current),
        maximum: cap(inherited.maximum),
    };
    // Best-effort: the child may already have exited (ESRCH).
    let _ = prlimit(Some(pid), Resource::As, limit);
}

pub(super) fn run_command(spec: &CommandSpec, deadline: Instant) -> Attempt {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Attempt::Failed(Error::Limit);
    }
    let mut child = match sheprd_client::new_command(spec.program)
        .args(&spec.args)
        .env("MALLOC_ARENA_MAX", "2")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == ErrorKind::NotFound => return Attempt::MissingTool,
        Err(error) => return Attempt::Failed(Error::Io(error)),
    };
    apply_memory_limit(&child);
    if let Err(error) = wait(&mut child, remaining) {
        return Attempt::Failed(error);
    }
    let output = if spec.resize_output {
        read_resized(&spec.output)
    } else {
        read(&spec.output)
    };
    match output {
        Ok(bytes) => Attempt::Produced(bytes),
        // Tools such as `ffmpeg -ss 00:00:01` on sub-second clips exit 0
        // without creating an output file.
        Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => {
            Attempt::Failed(Error::Unavailable)
        }
        Err(error) => Attempt::Failed(error),
    }
}

/// Reads a bounded PNG output (such as Ghostscript at 72 DPI) and scales it
/// down to fit within `MAX_SIDE × MAX_SIDE` if needed.
pub(super) fn read_resized(path: &Path) -> Result<Vec<u8>, Error> {
    let bytes = read_bounded_bytes(path)?;
    let (width, height) =
        image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png)
            .into_dimensions()?;
    if width == 0 || height == 0 {
        return Err(Error::Limit);
    }
    if width <= MAX_SIDE && height <= MAX_SIDE {
        return Ok(bytes);
    }
    if width > visual::MAX_IMAGE_SIDE || height > visual::MAX_IMAGE_SIDE {
        return Err(Error::Limit);
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(visual::MAX_IMAGE_SIDE);
    limits.max_image_height = Some(visual::MAX_IMAGE_SIDE);
    limits.max_alloc = Some(visual::MAX_DECODE_BYTES);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|error| match error {
        image::ImageError::Limits(_) => Error::Limit,
        other => Error::Decode(other),
    })?;
    let resized = decoded.thumbnail(MAX_SIDE, MAX_SIDE);
    let mut encoded = Vec::new();
    resized.write_to(&mut Cursor::new(&mut encoded), image::ImageFormat::Png)?;
    if encoded.len() as u64 > MAX_BYTES {
        return Err(Error::Limit);
    }
    let (out_width, out_height) =
        image::ImageReader::with_format(Cursor::new(&encoded), image::ImageFormat::Png)
            .into_dimensions()?;
    if out_width == 0 || out_height == 0 || out_width > MAX_SIDE || out_height > MAX_SIDE {
        return Err(Error::Limit);
    }
    Ok(encoded)
}
