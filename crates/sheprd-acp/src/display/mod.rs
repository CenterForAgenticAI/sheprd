//! Live display discovery and `SHFM`/`SHCF` binary push streaming for
//! `sheprd-acp display {list,stream,frame}`.
//!
//! Runs on remote hosts (over SSH/Cloud/WSL) and locally for ADB-connected
//! Android devices. Keeps zero dynamic C dependencies so Linux musl builds
//! remain completely static.

pub(crate) mod adb;
pub(crate) mod error;
pub(crate) mod host;
pub(crate) mod scrcpy;

pub use error::Error;

use base64::Engine as _;
#[cfg(any(target_os = "linux", test))]
use image::Rgb;
use image::{DynamicImage, ImageBuffer, Rgba, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use sheprd_chat_protocol::screen::{
    CONFIG_LEN, DisplayInventory, DisplayTargetSpec, FLAG_HEARTBEAT, FrameHeader,
    MAX_STREAM_JPEG_BYTES, StreamHandshake, StreamSpec, decode_config, encode_header,
    validate_jpeg_dimensions, write_handshake,
};
use std::{
    io::{self, BufWriter, Read, Write},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Idle keep-alive heartbeat interval matching `Stream.swift` / `stream.py`.
pub(crate) const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(5);

/// Subcommand parsed from `sheprd-acp display ...`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Command {
    List {
        json: bool,
    },
    Stream {
        target: DisplayTargetSpec,
        spec: StreamSpec,
    },
    Frame {
        target: DisplayTargetSpec,
        width: u32,
        quality: u8,
        since: Option<String>,
    },
}

/// Shared live-reconfiguration and stop state driven by `stdin` (`SHCF` / EOF).
pub(crate) struct StreamControl {
    spec: Mutex<StreamSpec>,
    generation: Mutex<u64>,
    stopped: AtomicBool,
    wake: Condvar,
}

impl StreamControl {
    pub(crate) fn new(initial: StreamSpec) -> Arc<Self> {
        Arc::new(Self {
            spec: Mutex::new(initial),
            generation: Mutex::new(0),
            stopped: AtomicBool::new(false),
            wake: Condvar::new(),
        })
    }

    pub(crate) fn spec(&self) -> StreamSpec {
        *self.spec.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn generation(&self) -> u64 {
        *self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake.notify_all();
    }

    pub(crate) fn update(&self, next: StreamSpec) {
        let mut guard = self.spec.lock().unwrap_or_else(PoisonError::into_inner);
        if *guard != next {
            *guard = next;
            drop(guard);
            let mut gen_guard = self
                .generation
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *gen_guard = gen_guard.wrapping_add(1);
            self.wake.notify_all();
        }
    }

    /// Waits up to `timeout` or until `stop()` or `update()` fires.
    pub(crate) fn wait(&self, seen_gen: u64, timeout: Duration) -> bool {
        let guard = self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.is_stopped() || *guard != seen_gen {
            return true;
        }
        let (guard, _) = self
            .wake
            .wait_timeout(guard, timeout)
            .unwrap_or_else(PoisonError::into_inner);
        self.is_stopped() || *guard != seen_gen
    }
}

/// Spawns a daemon reader thread consuming 12-byte `SHCF` live reconfigure
/// frames from `input` until EOF, immediately signaling `control.stop()`.
pub(crate) fn spawn_control_reader<R: Read + Send + 'static>(
    mut input: R,
    control: Arc<StreamControl>,
) {
    let _ = thread::Builder::new()
        .name("sheprd-display-ctl".into())
        .spawn(move || {
            let mut buf = [0u8; CONFIG_LEN];
            while !control.is_stopped() {
                if input.read_exact(&mut buf).is_err() {
                    control.stop();
                    return;
                }
                if let Ok(spec) = decode_config(&buf) {
                    control.update(spec);
                }
            }
        });
}

/// Framed `SHFM` writer shared across all capture backends.
pub(crate) struct FrameEmitter<W: Write> {
    out: BufWriter<W>,
    handshake_sent: bool,
    last_hash: Option<u64>,
    last_sent: Instant,
    last_screen: (u32, u32),
}

impl<W: Write> FrameEmitter<W> {
    pub(crate) fn new(writer: W) -> Self {
        Self {
            out: BufWriter::with_capacity(64 * 1024, writer),
            handshake_sent: false,
            last_hash: None,
            last_sent: Instant::now(),
            last_screen: (0, 0),
        }
    }

    pub(crate) fn send_handshake(
        &mut self,
        width: u32,
        height: u32,
        backend: &str,
    ) -> io::Result<()> {
        if self.handshake_sent {
            return Ok(());
        }
        self.handshake_sent = true;
        self.last_screen = (width, height);
        write_handshake(
            &mut self.out,
            &StreamHandshake {
                ok: true,
                stream: true,
                width,
                height,
                backend: Some(backend.to_owned()),
                code: None,
                message: None,
            },
        )
    }

    pub(crate) fn send_refusal(&mut self, code: &str, message: &str) -> io::Result<()> {
        if self.handshake_sent {
            return Ok(());
        }
        self.handshake_sent = true;
        write_handshake(
            &mut self.out,
            &StreamHandshake {
                ok: false,
                stream: false,
                width: 0,
                height: 0,
                backend: None,
                code: Some(code.to_owned()),
                message: Some(message.to_owned()),
            },
        )
    }

    /// Emits a JPEG frame if its hash changed (or `force` is true), returning
    /// `Ok(true)` if bytes were transmitted, `Ok(false)` if unchanged.
    pub(crate) fn emit_jpeg(
        &mut self,
        screen_w: u32,
        screen_h: u32,
        hash: u64,
        jpeg: &[u8],
        force: bool,
    ) -> io::Result<bool> {
        if jpeg.len() < 4 || jpeg.len() > MAX_STREAM_JPEG_BYTES {
            return Ok(false);
        }
        if validate_jpeg_dimensions(jpeg, (screen_w, screen_h)).is_none() {
            return Ok(false);
        }
        self.last_screen = (screen_w, screen_h);
        if !force && self.last_hash == Some(hash) {
            return Ok(false);
        }
        let header = encode_header(FrameHeader {
            screen_w,
            screen_h,
            hash,
            flags: 0,
            jpeg_len: jpeg.len(),
        });
        self.out.write_all(&header)?;
        self.out.write_all(jpeg)?;
        self.out.flush()?;
        self.last_hash = Some(hash);
        self.last_sent = Instant::now();
        Ok(true)
    }

    /// Emits a 0-payload `FLAG_HEARTBEAT` frame when `HEARTBEAT_INTERVAL` has elapsed.
    pub(crate) fn maybe_heartbeat(&mut self) -> io::Result<()> {
        if !self.handshake_sent || self.last_sent.elapsed() < HEARTBEAT_INTERVAL {
            return Ok(());
        }
        let header = encode_header(FrameHeader {
            screen_w: self.last_screen.0,
            screen_h: self.last_screen.1,
            hash: self.last_hash.unwrap_or(0),
            flags: FLAG_HEARTBEAT,
            jpeg_len: 0,
        });
        self.out.write_all(&header)?;
        self.out.flush()?;
        self.last_sent = Instant::now();
        Ok(())
    }

    pub(crate) fn handshake_sent(&self) -> bool {
        self.handshake_sent
    }
}

/// Fast 64-bit hash over `(width, height, bytes)` for idle-frame skipping.
pub(crate) fn hash_bytes64(width: u32, height: u32, data: &[u8]) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(width.to_be_bytes());
    hasher.update(height.to_be_bytes());
    hasher.update(data);
    let digest = hasher.finalize();
    u64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// Downscales an RGBA framebuffer (portrait-aware longest edge) and encodes JPEG.
pub(crate) fn encode_rgba_jpeg(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    spec: StreamSpec,
) -> Result<Vec<u8>, Error> {
    let img = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, rgba)
        .ok_or_else(|| Error::Decode("RGBA buffer size mismatch".into()))?;
    encode_dynamic_jpeg(DynamicImage::ImageRgba8(img), width, height, spec)
}

/// Downscales an RGB framebuffer (portrait-aware longest edge) and encodes JPEG.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn encode_rgb_jpeg(
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    spec: StreamSpec,
) -> Result<Vec<u8>, Error> {
    let img = ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(width, height, rgb)
        .ok_or_else(|| Error::Decode("RGB buffer size mismatch".into()))?;
    encode_dynamic_jpeg(DynamicImage::ImageRgb8(img), width, height, spec)
}

pub(crate) fn encode_dynamic_jpeg(
    img: DynamicImage,
    screen_w: u32,
    screen_h: u32,
    spec: StreamSpec,
) -> Result<Vec<u8>, Error> {
    let (target_w, target_h) = spec.scaled_dimensions(screen_w, screen_h);
    let resized = if target_w != img.width() || target_h != img.height() {
        img.resize_exact(target_w, target_h, FilterType::Triangle)
    } else {
        img
    };
    let rgb = resized.to_rgb8();
    let mut out = Vec::with_capacity(64 * 1024);
    JpegEncoder::new_with_quality(&mut out, spec.quality)
        .encode_image(&rgb)
        .map_err(|e| Error::Encode(e.to_string()))?;
    Ok(out)
}

#[derive(Serialize)]
struct SingleFrameReply {
    ok: bool,
    width: u32,
    height: u32,
    hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    jpeg: Option<String>,
}

/// Executes a `sheprd-acp display` subcommand.
pub(crate) fn run(command: Command) -> Result<(), Error> {
    match command {
        Command::List { json } => run_list(json),
        Command::Stream { target, spec } => run_stream(target, spec),
        Command::Frame {
            target,
            width,
            quality,
            since,
        } => run_frame(target, width, quality, since),
    }
}

fn run_list(json: bool) -> Result<(), Error> {
    let mut displays = host::list_displays();
    displays.extend(adb::list_devices());
    displays.truncate(sheprd_chat_protocol::screen::MAX_DISPLAYS);
    if json {
        let inventory = DisplayInventory { displays };
        println!("{}", serde_json::to_string(&inventory)?);
    } else {
        for d in displays {
            println!("{}\t{}\t{}", d.id, d.state, d.label);
        }
    }
    Ok(())
}

fn run_stream(target: DisplayTargetSpec, spec: StreamSpec) -> Result<(), Error> {
    let control = StreamControl::new(spec);
    spawn_control_reader(io::stdin(), control.clone());
    let mut emitter = FrameEmitter::new(io::stdout());
    let result = match target {
        DisplayTargetSpec::Android { serial } => {
            scrcpy::stream_android(&serial, control, &mut emitter)
        }
        DisplayTargetSpec::Host { display_id } => {
            host::stream_host(display_id.as_deref(), control, &mut emitter)
        }
    };
    if let Err(err) = result {
        if !emitter.handshake_sent() {
            let _ = emitter.send_refusal(err.refusal_code(), &err.to_string());
            return Ok(());
        }
        return Err(err);
    }
    Ok(())
}

fn run_frame(
    target: DisplayTargetSpec,
    width: u32,
    quality: u8,
    since: Option<String>,
) -> Result<(), Error> {
    let spec = StreamSpec::new(width, quality, 1);
    let (screen_w, screen_h, hash, jpeg) = match target {
        DisplayTargetSpec::Android { serial } => adb::capture_single_frame(&serial, spec)?,
        DisplayTargetSpec::Host { display_id } => {
            host::capture_single_frame(display_id.as_deref(), spec)?
        }
    };
    // Include requested width and quality in the ETag hash so switching out of
    // Eco mode or expanding an unchanged screen never falsely returns 304.
    let hash_hex = format!("{hash:016x}-{}-{}", spec.width, spec.quality);
    let encoded = if since.as_deref() == Some(hash_hex.as_str()) {
        None
    } else {
        Some(base64::engine::general_purpose::STANDARD.encode(jpeg))
    };
    let reply = SingleFrameReply {
        ok: true,
        width: screen_w,
        height: screen_h,
        hash: hash_hex,
        jpeg: encoded,
    };
    println!("{}", serde_json::to_string(&reply)?);
    Ok(())
}

#[cfg(test)]
mod tests;
