//! Pure-Rust ADB TCP client (`127.0.0.1:5037`) for zero-spawn device discovery
//! and Tier-3 universal raw RGBA framebuffer capture (`exec:screencap`).

use super::{Error, FrameEmitter, StreamControl, encode_rgba_jpeg, hash_bytes64};
use sheprd_chat_protocol::screen::{
    AndroidTransport, DisplayDescriptor, DisplayKind, MAX_SCREEN_DIMENSION, StreamSpec,
    valid_target_id,
};
use std::{
    env,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::Duration,
};

const DEFAULT_ADB_PORT: u16 = 5037;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(600);
const IO_TIMEOUT: Duration = Duration::from_secs(4);
/// Hard cap on raw uncompressed RGBA framebuffer read from ADB (~128 MiB covers up to 5700x5700).
const MAX_RAW_FRAMEBUFFER_BYTES: usize = 128 << 20;
const MAX_ADB_LIST_BYTES: usize = 64 * 1024;
const IDLE_MIN_DELAY: Duration = Duration::from_millis(120);
const IDLE_MAX_DELAY: Duration = Duration::from_secs(1);

fn adb_addr() -> SocketAddr {
    let port = env::var("ANDROID_ADB_SERVER_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_ADB_PORT);
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// Connects to the local ADB server and sends one length-prefixed command.
fn adb_connect(command: &str) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect_timeout(&adb_addr(), CONNECT_TIMEOUT)?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    send_adb_command(&mut stream, command)?;
    Ok(stream)
}

fn send_adb_command(stream: &mut TcpStream, command: &str) -> io::Result<()> {
    let header = format!("{:04x}{command}", command.len());
    stream.write_all(header.as_bytes())?;
    stream.flush()?;
    let mut status = [0u8; 4];
    stream.read_exact(&mut status)?;
    if &status == b"OKAY" {
        return Ok(());
    }
    if &status == b"FAIL" {
        let msg = read_adb_string(stream, 1024).unwrap_or_else(|_| "ADB command failed".into());
        return Err(io::Error::other(msg));
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "unexpected ADB server response",
    ))
}

fn read_adb_string(stream: &mut impl Read, max_len: usize) -> io::Result<String> {
    let mut len_hex = [0u8; 4];
    stream.read_exact(&mut len_hex)?;
    let hex_str = std::str::from_utf8(&len_hex)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 ADB length"))?;
    let len = usize::from_str_radix(hex_str, 16)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid ADB hex length"))?;
    if len > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ADB reply exceeds limit",
        ));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Locates the `adb` binary without spawning a shell.
pub(crate) fn find_adb_binary() -> Option<PathBuf> {
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(adb_name());
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let mut candidates = Vec::new();
    for env_key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(root) = env::var_os(env_key) {
            candidates.push(PathBuf::from(root).join("platform-tools").join(adb_name()));
        }
    }
    if let Some(home) = env::home_dir() {
        candidates.push(home.join("Android/Sdk/platform-tools").join(adb_name()));
        candidates.push(
            home.join("Library/Android/sdk/platform-tools")
                .join(adb_name()),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn adb_name() -> &'static str {
    if cfg!(windows) { "adb.exe" } else { "adb" }
}

/// Lists Android devices connected to this host's ADB server without starting
/// `adb` on hosts that don't have it.
pub(crate) fn list_devices() -> Vec<DisplayDescriptor> {
    if let Ok(mut stream) = adb_connect("host:devices-l")
        && let Ok(raw) = read_adb_string(&mut stream, MAX_ADB_LIST_BYTES)
    {
        return parse_devices_l(&raw);
    }
    // Fallback: only if `adb` binary exists locally, query once (bounded).
    let Some(adb) = find_adb_binary() else {
        return Vec::new();
    };
    let Ok(output) = sheprd_client::new_command(&adb)
        .args(["devices", "-l"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_devices_l(&text)
}

/// Parses `host:devices-l` / `adb devices -l` output into validated descriptors.
pub(crate) fn parse_devices_l(raw: &str) -> Vec<DisplayDescriptor> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of devices") || trimmed.starts_with('*')
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        if !valid_target_id(serial) {
            continue;
        }
        let mut model = None;
        let mut device = None;
        let mut has_usb = false;
        for token in parts {
            if let Some(val) = token.strip_prefix("model:") {
                model = Some(val.replace('_', " "));
            } else if let Some(val) = token.strip_prefix("device:") {
                device = Some(val.to_owned());
            } else if token.starts_with("usb:") {
                has_usb = true;
            }
        }
        let transport = if serial.starts_with("emulator-") {
            AndroidTransport::Emulator
        } else if serial.contains(':') {
            AndroidTransport::Tcp
        } else if has_usb {
            AndroidTransport::Usb
        } else {
            AndroidTransport::Usb
        };
        let label = model
            .clone()
            .or(device)
            .unwrap_or_else(|| serial.to_owned());
        out.push(DisplayDescriptor {
            id: format!("android:{serial}"),
            kind: DisplayKind::AndroidDevice,
            label,
            state: state.to_owned(),
            online: state == "device",
            serial: Some(serial.to_owned()),
            model,
            transport: Some(transport),
            width: None,
            height: None,
        });
    }
    out
}

/// Verifies device state before starting capture so unauthorized/offline phones
/// immediately return an actionable structured refusal.
pub(crate) fn check_device_ready(serial: &str) -> Result<(), Error> {
    if !valid_target_id(serial) {
        return Err(Error::refusal("invalid_target", "invalid Android serial"));
    }
    let devices = list_devices();
    let Some(found) = devices
        .into_iter()
        .find(|d| d.serial.as_deref() == Some(serial))
    else {
        return Err(Error::refusal(
            "not_found",
            format!("Android device {serial} is not connected"),
        ));
    };
    match found.state.as_str() {
        "device" => Ok(()),
        "unauthorized" => Err(Error::refusal(
            "unauthorized",
            format!("Tap Allow USB Debugging on {} ({serial})", found.label),
        )),
        "offline" => Err(Error::refusal(
            "offline",
            format!("Android device {} ({serial}) is offline", found.label),
        )),
        other => Err(Error::refusal(
            "unavailable",
            format!("Android device {} is in state {other}", found.label),
        )),
    }
}

/// Decoded raw uncompressed RGBA framebuffer from Android `screencap`.
pub(crate) struct RawScreencap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// Parses Android's raw `screencap` binary output (both v1 12-byte header and
/// Android 8+ v2 16-byte header with colorspace field).
pub(crate) fn parse_raw_screencap(raw: &[u8]) -> Result<RawScreencap, Error> {
    if raw.len() < 12 {
        return Err(Error::Decode("truncated screencap header".into()));
    }
    let width = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let height = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    let format = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    if width == 0 || height == 0 || width > MAX_SCREEN_DIMENSION || height > MAX_SCREEN_DIMENSION {
        return Err(Error::Decode(format!(
            "invalid screencap dimensions {width}x{height}"
        )));
    }
    // Android PIXEL_FORMAT_RGBA_8888 = 1, RGBX_8888 = 2, BGRA_8888 = 5.
    let pixel_bytes = usize::try_from(u64::from(width) * u64::from(height) * 4)
        .map_err(|_| Error::Decode("screencap pixel size overflow".into()))?;
    let header_len = if raw.len() >= 16 + pixel_bytes {
        16
    } else if raw.len() >= 12 + pixel_bytes {
        12
    } else {
        return Err(Error::Decode(format!(
            "short screencap buffer: got {} bytes for {width}x{height}",
            raw.len()
        )));
    };
    let mut pixels = raw[header_len..header_len + pixel_bytes].to_vec();
    match format {
        1 => {} // RGBA_8888
        2 => {
            // RGBX_8888: force opaque alpha.
            for chunk in pixels.chunks_exact_mut(4) {
                chunk[3] = 255;
            }
        }
        5 => {
            // BGRA_8888 -> RGBA_8888.
            for chunk in pixels.chunks_exact_mut(4) {
                chunk.swap(0, 2);
            }
        }
        other => {
            return Err(Error::Decode(format!(
                "unsupported Android screencap pixel format {other}"
            )));
        }
    }
    Ok(RawScreencap {
        width,
        height,
        rgba: pixels,
    })
}

/// Captures raw RGBA framebuffer directly over the local ADB server TCP socket
/// (avoiding spawning a new `adb` process on every frame).
pub(crate) fn capture_raw_screencap(serial: &str) -> Result<RawScreencap, Error> {
    if !valid_target_id(serial) {
        return Err(Error::refusal("invalid_target", "invalid Android serial"));
    }
    let mut stream = adb_connect(&format!("host:transport:{serial}"))
        .map_err(|e| Error::refusal("unavailable", format!("ADB transport error: {e}")))?;
    send_adb_command(&mut stream, "exec:screencap")
        .map_err(|e| Error::refusal("unavailable", format!("ADB screencap failed: {e}")))?;

    let mut raw = Vec::with_capacity(4 * 1024 * 1024);
    let mut limited = stream.take((MAX_RAW_FRAMEBUFFER_BYTES + 1) as u64);
    limited.read_to_end(&mut raw)?;
    if raw.len() > MAX_RAW_FRAMEBUFFER_BYTES {
        return Err(Error::Decode("screencap exceeded maximum size".into()));
    }
    parse_raw_screencap(&raw)
}

/// Captures one scaled JPEG frame from Android device `serial`.
pub(crate) fn capture_single_frame(
    serial: &str,
    spec: StreamSpec,
) -> Result<(u32, u32, u64, Vec<u8>), Error> {
    check_device_ready(serial)?;
    let raw = capture_raw_screencap(serial)?;
    let hash = hash_bytes64(raw.width, raw.height, &raw.rgba);
    let jpeg = encode_rgba_jpeg(raw.width, raw.height, raw.rgba, spec)?;
    Ok((raw.width, raw.height, hash, jpeg))
}

/// Tier 3 universal zero-dependency stream loop using raw RGBA `exec:screencap`
/// over the ADB TCP socket. Hashes raw RGBA *before* downscaling/JPEG encoding
/// so idle screens use near-zero CPU and send 0 image bytes.
pub(crate) fn stream_raw_screencap<W: Write>(
    serial: &str,
    control: Arc<StreamControl>,
    emitter: &mut FrameEmitter<W>,
) -> Result<(), Error> {
    check_device_ready(serial)?;
    let mut last_raw_hash: Option<u64> = None;
    let mut last_spec = control.spec();
    let mut idle_delay = IDLE_MIN_DELAY;

    while !control.is_stopped() {
        let gen_before = control.generation();
        let spec = control.spec();
        let spec_changed = spec != last_spec;

        match capture_raw_screencap(serial) {
            Ok(raw) => {
                if !emitter.handshake_sent() {
                    emitter.send_handshake(raw.width, raw.height, "adb-raw")?;
                }
                let raw_hash = hash_bytes64(raw.width, raw.height, &raw.rgba);
                if last_raw_hash == Some(raw_hash) && !spec_changed {
                    emitter.maybe_heartbeat()?;
                    idle_delay = (idle_delay * 2).min(IDLE_MAX_DELAY);
                } else {
                    let jpeg = encode_rgba_jpeg(raw.width, raw.height, raw.rgba, spec)?;
                    emitter.emit_jpeg(raw.width, raw.height, raw_hash, &jpeg, spec_changed)?;
                    last_raw_hash = Some(raw_hash);
                    last_spec = spec;
                    let min_gap = Duration::from_millis(1_000 / u64::from(spec.max_fps.max(1)));
                    idle_delay = min_gap.max(IDLE_MIN_DELAY);
                }
            }
            Err(err) => {
                if !emitter.handshake_sent() {
                    return Err(err);
                }
                // Device unplugged or went offline mid-stream: terminate cleanly.
                return Err(err);
            }
        }

        if control.wait(gen_before, idle_delay) {
            // Woken early by SHCF config change or stop.
            idle_delay = IDLE_MIN_DELAY;
        }
    }
    Ok(())
}
