//! Persistent raw-binary push stream hub over vsock for local VMs.
//!
//! Opens at most one vsock connection (`op: "stream"`) per actively watched
//! local VM. The guest pushes raw JPEG frames only when the display actually
//! changes (native `SCStream` compositor damage on macOS; cached Wayland loop
//! woken on guest actions on Linux). Multiple desktop panes and paired phones
//! share the single stream, dynamically reconfiguring resolution/quality/fps
//! via 12-byte `SHCF` control frames and closing the vsock immediately when
//! the last viewer leaves so idle CPU returns to 0%.

use gpui::{App, Global, Image, ImageFormat};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// 4-byte magic prefix for guest -> host binary frame headers.
pub(crate) const FRAME_MAGIC: [u8; 4] = *b"SHFM";
/// 4-byte magic prefix for host -> guest live reconfigure packets.
pub(crate) const CONFIG_MAGIC: [u8; 4] = *b"SHCF";
/// Binary frame header byte size: magic(4) + w(4) + h(4) + hash(8) + flags(4) + len(4).
pub(crate) const HEADER_LEN: usize = 28;
/// Binary control packet byte size: magic(4) + w(4) + q(1) + fps(1) + reserved(2).
pub(crate) const CONFIG_LEN: usize = 12;
/// Frame header flag indicating an idle keep-alive heartbeat (0 JPEG bytes).
pub(crate) const FLAG_HEARTBEAT: u32 = 1;
/// Hard cap on a single streamed JPEG payload (matches guest agents).
pub(crate) const MAX_STREAM_JPEG_BYTES: usize = 4 << 20;
/// Hard cap on announced screen pixel dimensions (matches `wire::MAX_PNG_DIMENSION`).
pub(crate) const MAX_SCREEN_DIMENSION: u32 = 16_384;
/// Hard cap on decoded stream JPEG pixel width/height and total pixels to
/// prevent a compromised guest from pushing decompression-bomb JPEGs into the host.
const MAX_STREAM_DIMENSION: u32 = 4_096;
const MAX_STREAM_PIXELS: u64 = 4_096 * 2_560;
/// Hard cap on incoming stream bytes per 1-second window so a compromised or
/// buggy guest cannot flood the host CPU/allocator over vsock.
const MAX_STREAM_BYTES_PER_SEC: usize = 32 << 20;

/// Receive-side sliding 1-second budget enforcing negotiated `max_fps` and a
/// byte-rate cap on incoming guest stream frames.
#[derive(Debug)]
struct StreamRateLimiter {
    window_start: Instant,
    window_bytes: usize,
    window_frames: usize,
    last_published: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RateVerdict {
    /// Publish this frame to viewers.
    Accept,
    /// Frame arrived faster than negotiated `max_fps` within burst allowance;
    /// skip decoding/publishing without closing the stream.
    Drop,
    /// Sustained byte or frame flood; close the stream.
    Flood,
}

impl StreamRateLimiter {
    fn new(now: Instant) -> Self {
        Self {
            window_start: now,
            window_bytes: 0,
            window_frames: 0,
            last_published: None,
        }
    }

    fn check(&mut self, now: Instant, payload_bytes: usize, max_fps: u8) -> RateVerdict {
        if now.saturating_duration_since(self.window_start) >= Duration::from_secs(1) {
            self.window_start = now;
            self.window_bytes = 0;
            self.window_frames = 0;
        }
        self.window_bytes = self.window_bytes.saturating_add(payload_bytes);
        self.window_frames = self.window_frames.saturating_add(1);
        let max_burst_frames = usize::from(max_fps.clamp(1, 30)).saturating_mul(2).max(10);
        if self.window_bytes > MAX_STREAM_BYTES_PER_SEC || self.window_frames > max_burst_frames {
            return RateVerdict::Flood;
        }
        let min_gap = Duration::from_millis(1_000 / u64::from(max_fps.clamp(1, 30)));
        // Allow small compositor jitter (85% of nominal interval).
        let jitter_gap = min_gap.mul_f32(0.85);
        if self
            .last_published
            .is_some_and(|prev| now.saturating_duration_since(prev) < jitter_gap)
        {
            return RateVerdict::Drop;
        }
        self.last_published = Some(now);
        RateVerdict::Accept
    }
}

/// Requested capture profile for a single viewer lease.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StreamSpec {
    pub(crate) width: u32,
    pub(crate) quality: u8,
    pub(crate) max_fps: u8,
}

impl StreamSpec {
    pub(crate) fn new(width: u32, quality: u8, max_fps: u8) -> Self {
        Self {
            width: width.clamp(160, 1920),
            quality: quality.clamp(20, 95),
            max_fps: max_fps.clamp(1, 30),
        }
    }

    pub(crate) fn merge(specs: impl IntoIterator<Item = Self>) -> Option<Self> {
        specs.into_iter().reduce(|acc, next| Self {
            width: acc.width.max(next.width),
            quality: acc.quality.max(next.quality),
            max_fps: acc.max_fps.max(next.max_fps),
        })
    }
}

/// Decoded 24-byte `SHFM` binary header from the guest agent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FrameHeader {
    pub(crate) screen_w: u32,
    pub(crate) screen_h: u32,
    pub(crate) hash: u64,
    pub(crate) flags: u32,
    pub(crate) jpeg_len: usize,
}

/// Encodes a 12-byte `SHCF` live reconfigure frame for the guest agent.
pub(crate) fn encode_config(spec: StreamSpec) -> [u8; CONFIG_LEN] {
    let spec = StreamSpec::new(spec.width, spec.quality, spec.max_fps);
    let mut out = [0u8; CONFIG_LEN];
    out[0..4].copy_from_slice(&CONFIG_MAGIC);
    out[4..8].copy_from_slice(&spec.width.to_be_bytes());
    out[8] = spec.quality;
    out[9] = spec.max_fps;
    out
}

/// Decodes and validates a 28-byte `SHFM` header from the guest agent.
pub(crate) fn decode_header(buf: &[u8; HEADER_LEN]) -> Result<FrameHeader, &'static str> {
    if buf[0..4] != FRAME_MAGIC {
        return Err("unexpected stream frame magic");
    }
    let screen_w = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let screen_h = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
    let hash = u64::from_be_bytes([
        buf[12], buf[13], buf[14], buf[15], buf[16], buf[17], buf[18], buf[19],
    ]);
    let flags = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
    let jpeg_len = u32::from_be_bytes([buf[24], buf[25], buf[26], buf[27]]) as usize;
    if jpeg_len > MAX_STREAM_JPEG_BYTES {
        return Err("stream frame exceeds size limit");
    }
    if flags & FLAG_HEARTBEAT == 0
        && (screen_w == 0
            || screen_h == 0
            || screen_w > MAX_SCREEN_DIMENSION
            || screen_h > MAX_SCREEN_DIMENSION
            || jpeg_len < 4)
    {
        return Err("invalid stream frame dimensions or length");
    }
    Ok(FrameHeader {
        screen_w,
        screen_h,
        hash,
        flags,
        jpeg_len,
    })
}

/// Reads a JPEG's SOF header without decoding pixels and verifies its pixel
/// dimensions are non-zero, within the announced screen bounds, and below the
/// host decompression-bomb cap.
pub(crate) fn validate_jpeg_dimensions(jpeg: &[u8], screen: (u32, u32)) -> Option<(u32, u32)> {
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg)
            .into_dimensions()
            .ok()?;
    let max_w = screen.0.min(MAX_STREAM_DIMENSION);
    let max_h = screen.1.min(MAX_STREAM_DIMENSION);
    if w == 0 || h == 0 || w > max_w || h > max_h || u64::from(w) * u64::from(h) > MAX_STREAM_PIXELS
    {
        return None;
    }
    Some((w, h))
}

/// Most recent decoded frame published by a guest push stream.
#[derive(Clone)]
pub(crate) struct StreamFrame {
    pub(crate) hash: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Actual pixel width of the encoded JPEG payload (may be larger than what
    /// an Eco phone requested if a desktop viewer is also attached).
    pub(crate) encoded_width: u32,
    /// JPEG quality used to encode this payload.
    pub(crate) encoded_quality: u8,
    pub(crate) jpeg: Arc<[u8]>,
    pub(crate) image: Arc<Image>,
    pub(crate) seq: u64,
    pub(crate) received_at: Instant,
}

/// Current state of a local VM's push stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StreamStatus {
    Connecting,
    Streaming,
    Unsupported,
    Failed(String),
    Stopped,
}

/// Point-in-time snapshot read by desktop viewers or remote frame requests.
#[derive(Clone)]
pub(crate) struct StreamSnapshot {
    pub(crate) status: StreamStatus,
    pub(crate) frame: Option<Arc<StreamFrame>>,
}

struct ViewerLease {
    spec: StreamSpec,
    expires_at: Instant,
}

struct SharedState {
    latest: Mutex<Option<Arc<StreamFrame>>>,
    status: Mutex<StreamStatus>,
    desired: Mutex<StreamSpec>,
    stop: AtomicBool,
    /// Latest viewer expiry as milliseconds since `origin`, so the background
    /// reader exits cleanly if all viewers stop refreshing without unsubscribing.
    origin: Instant,
    lease_until_ms: AtomicU64,
    #[cfg(target_os = "macos")]
    writer: Mutex<Option<std::os::unix::net::UnixStream>>,
}

impl SharedState {
    fn new(spec: StreamSpec, lease_until: Instant) -> Self {
        let origin = Instant::now();
        let ms = lease_until
            .saturating_duration_since(origin)
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        Self {
            latest: Mutex::new(None),
            status: Mutex::new(StreamStatus::Connecting),
            desired: Mutex::new(spec),
            stop: AtomicBool::new(false),
            origin,
            lease_until_ms: AtomicU64::new(ms),
            #[cfg(target_os = "macos")]
            writer: Mutex::new(None),
        }
    }

    fn extend_lease(&self, until: Instant) {
        let ms: u64 = until
            .saturating_duration_since(self.origin)
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        self.lease_until_ms.store(ms, Ordering::Release);
    }

    #[cfg(target_os = "macos")]
    fn is_expired(&self) -> bool {
        let elapsed: u64 = self
            .origin
            .elapsed()
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        elapsed > self.lease_until_ms.load(Ordering::Acquire)
    }

    fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        #[cfg(target_os = "macos")]
        if let Some(stream) = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn update_spec(&self, spec: StreamSpec) {
        let mut desired = self.desired.lock().unwrap_or_else(PoisonError::into_inner);
        if *desired == spec {
            return;
        }
        *desired = spec;
        drop(desired);
        #[cfg(target_os = "macos")]
        {
            let packet = encode_config(spec);
            let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(stream) = writer.as_mut() {
                use std::io::Write as _;
                let _ = stream.write_all(&packet);
                let _ = stream.flush();
            }
        }
    }

    fn snapshot(&self) -> StreamSnapshot {
        let status = self
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let frame = self
            .latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        StreamSnapshot { status, frame }
    }
}

struct MachineStream {
    viewers: HashMap<String, ViewerLease>,
    shared: Arc<SharedState>,
    retry_after: Option<Instant>,
}

/// App-wide hub managing persistent binary push streams for local VMs.
#[derive(Default)]
pub(crate) struct StreamHub {
    streams: HashMap<String, MachineStream>,
    unsupported: HashSet<String>,
}

impl Global for StreamHub {}

/// Clears cached `stream`-op fallback for `name`, e.g. when a VM restarts.
pub(crate) fn reset_capability(name: &str, cx: &mut App) {
    if cx.has_global::<StreamHub>() {
        let hub = cx.global_mut::<StreamHub>();
        hub.unsupported.remove(name);
        if let Some(entry) = hub.streams.remove(name) {
            entry.shared.shutdown();
        }
    }
}

/// Registers or refreshes a viewer lease on local VM `name`, starting or
/// reconfiguring the shared guest push stream as needed, and returns the
/// latest stream snapshot.
pub(crate) fn subscribe(
    viewer_id: &str,
    name: &str,
    spec: StreamSpec,
    ttl: Duration,
    cx: &mut App,
) -> StreamSnapshot {
    let spec = StreamSpec::new(spec.width, spec.quality, spec.max_fps);
    let now = Instant::now();
    let expires_at = now + ttl;

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (viewer_id, name, spec, expires_at, cx);
        return StreamSnapshot {
            status: StreamStatus::Unsupported,
            frame: None,
        };
    }

    #[cfg(target_os = "macos")]
    {
        let unsupported = cx
            .try_global::<StreamHub>()
            .is_some_and(|hub| hub.unsupported.contains(name));
        if unsupported {
            return StreamSnapshot {
                status: StreamStatus::Unsupported,
                frame: None,
            };
        }

        let Ok(parsed_name) = super::Name::try_from(name.to_owned()) else {
            return StreamSnapshot {
                status: StreamStatus::Failed("Unknown machine".into()),
                frame: None,
            };
        };
        if super::status(&parsed_name) != super::Status::Running {
            return StreamSnapshot {
                status: StreamStatus::Stopped,
                frame: None,
            };
        }

        let hub = cx.default_global::<StreamHub>();
        // Prune expired leases across this machine and decide whether we need to start.
        let mut need_spawn: Option<(Arc<SharedState>, StreamSpec)> = None;
        let snapshot = if let Some(entry) = hub.streams.get_mut(name) {
            entry.viewers.retain(|_, lease| lease.expires_at > now);
            entry
                .viewers
                .insert(viewer_id.to_owned(), ViewerLease { spec, expires_at });
            let max_expiry = entry
                .viewers
                .values()
                .map(|lease| lease.expires_at)
                .max()
                .unwrap_or(expires_at);
            let desired = StreamSpec::merge(entry.viewers.values().map(|l| l.spec)).unwrap_or(spec);

            let snap = entry.shared.snapshot();
            match snap.status {
                StreamStatus::Unsupported => {
                    hub.unsupported.insert(name.to_owned());
                    entry.shared.shutdown();
                    hub.streams.remove(name);
                    return StreamSnapshot {
                        status: StreamStatus::Unsupported,
                        frame: None,
                    };
                }
                StreamStatus::Stopped | StreamStatus::Failed(_) => {
                    let can_retry = entry.retry_after.is_none_or(|at| now >= at);
                    if can_retry {
                        let shared = Arc::new(SharedState::new(desired, max_expiry));
                        // Preserve the last rendered frame while reconnecting so the UI never flickers.
                        if let Some(prev) = snap.frame.clone() {
                            *shared.latest.lock().unwrap_or_else(PoisonError::into_inner) =
                                Some(prev);
                        }
                        entry.shared.shutdown();
                        entry.shared = shared.clone();
                        entry.retry_after = Some(now + Duration::from_secs(2));
                        need_spawn = Some((shared, desired));
                        entry.shared.snapshot()
                    } else {
                        snap
                    }
                }
                StreamStatus::Connecting | StreamStatus::Streaming => {
                    entry.shared.extend_lease(max_expiry);
                    entry.shared.update_spec(desired);
                    snap
                }
            }
        } else {
            let shared = Arc::new(SharedState::new(spec, expires_at));
            let mut viewers = HashMap::new();
            viewers.insert(viewer_id.to_owned(), ViewerLease { spec, expires_at });
            let snap = shared.snapshot();
            hub.streams.insert(
                name.to_owned(),
                MachineStream {
                    viewers,
                    shared: shared.clone(),
                    retry_after: Some(now + Duration::from_secs(2)),
                },
            );
            need_spawn = Some((shared, spec));
            snap
        };

        if let Some((shared, initial_spec)) = need_spawn {
            spawn_macos_stream(parsed_name, initial_spec, shared, cx);
        }
        snapshot
    }
}

/// Releases a viewer's lease on `name`, downgrading the guest stream spec or
/// closing the vsock immediately if no viewers remain.
pub(crate) fn unsubscribe(viewer_id: &str, name: &str, cx: &mut App) {
    if !cx.has_global::<StreamHub>() {
        return;
    }
    let hub = cx.global_mut::<StreamHub>();
    let now = Instant::now();
    let should_remove = if let Some(entry) = hub.streams.get_mut(name) {
        entry.viewers.remove(viewer_id);
        entry.viewers.retain(|_, lease| lease.expires_at > now);
        if entry.viewers.is_empty() {
            entry.shared.shutdown();
            true
        } else {
            if let Some(max_expiry) = entry.viewers.values().map(|l| l.expires_at).max() {
                entry.shared.extend_lease(max_expiry);
            }
            if let Some(desired) = StreamSpec::merge(entry.viewers.values().map(|l| l.spec)) {
                entry.shared.update_spec(desired);
            }
            false
        }
    } else {
        false
    };
    if should_remove {
        hub.streams.remove(name);
    }
}

/// Touches an ephemeral phone/remote viewer lease and returns an immediately
/// available push-stream frame if one is active (zero extra guest capture).
pub(crate) fn touch_remote_frame(
    name: &str,
    width: u32,
    quality: u8,
    cx: &mut App,
) -> Option<Arc<StreamFrame>> {
    let snap = subscribe(
        "remote-http",
        name,
        StreamSpec::new(width, quality, 6),
        Duration::from_secs(10),
        cx,
    );
    if snap.status == StreamStatus::Streaming {
        snap.frame
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn spawn_macos_stream(
    name: super::Name,
    initial_spec: StreamSpec,
    shared: Arc<SharedState>,
    cx: &mut App,
) {
    use super::agent::wire;
    use gpui::AsyncApp;
    use std::{os::unix::net::UnixStream, sync::mpsc};

    let connecting = super::vm::connect_agent(&name, wire::PORT, cx);
    let background = cx.background_executor().clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let fd = match connecting.await {
            Ok(fd) => fd,
            Err(error) => {
                *shared.status.lock().unwrap_or_else(PoisonError::into_inner) =
                    StreamStatus::Failed(error.to_string());
                cx.update(|cx| cx.refresh_windows());
                return;
            }
        };
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let (wake_tx, mut wake_rx) = mpsc::sync_channel::<()>(1);
        let stream = UnixStream::from(fd);
        if std::thread::Builder::new()
            .name(format!("sheprd-vm-stream-{name}"))
            .spawn(move || run_reader(stream, initial_spec, shared, wake_tx))
            .is_err()
        {
            return;
        }
        while let Some(rx) = background
            .spawn(async move { wake_rx.recv().ok().map(|()| wake_rx) })
            .await
        {
            wake_rx = rx;
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
}

#[cfg(target_os = "macos")]
fn run_reader(
    mut stream: std::os::unix::net::UnixStream,
    initial_spec: StreamSpec,
    shared: Arc<SharedState>,
    wake: std::sync::mpsc::SyncSender<()>,
) {
    use super::agent::{self, wire};
    use std::io::{ErrorKind, Read as _, Write as _};

    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let request = wire::Request::Stream {
        width: initial_spec.width,
        quality: initial_spec.quality,
        max_fps: initial_spec.max_fps,
    };
    let reply_raw = match wire::exchange(&stream, &request) {
        Ok(raw) => raw,
        Err(error) => {
            set_status(&shared, StreamStatus::Failed(error.to_string()), &wake);
            return;
        }
    };
    let reply = match wire::parse::<wire::StreamReply>(&reply_raw) {
        Ok(reply) if reply.stream => reply,
        Ok(_) => {
            set_status(&shared, StreamStatus::Unsupported, &wake);
            return;
        }
        Err(agent::Error::Refused {
            refusal: agent::Refusal::Invalid,
            ..
        }) => {
            set_status(&shared, StreamStatus::Unsupported, &wake);
            return;
        }
        Err(error) => {
            set_status(&shared, StreamStatus::Failed(error.to_string()), &wake);
            return;
        }
    };
    let _ = (reply.width, reply.height);

    if let Ok(writer) = stream.try_clone() {
        let _ = writer.set_write_timeout(Some(Duration::from_secs(2)));
        *shared.writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(writer);
    }

    // If a viewer changed desired spec while connecting, send SHCF immediately.
    let current_desired = *shared
        .desired
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if current_desired != initial_spec {
        let packet = encode_config(current_desired);
        let _ = stream.write_all(&packet);
        let _ = stream.flush();
    }

    set_status(&shared, StreamStatus::Streaming, &wake);

    let mut seq: u64 = shared
        .latest
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or(0, |f| f.seq);
    let mut limiter = StreamRateLimiter::new(Instant::now());

    loop {
        if shared.stop.load(Ordering::Acquire) || shared.is_expired() {
            break;
        }

        // Wait on the first byte with a 2s timeout so we check lease expiry cleanly
        // without ever splitting a partial frame header.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut header_buf = [0u8; HEADER_LEN];
        match stream.read(&mut header_buf[..1]) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                continue;
            }
            Err(err) => {
                if !shared.stop.load(Ordering::Acquire) {
                    set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
                }
                return;
            }
        }

        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        if let Err(err) = stream.read_exact(&mut header_buf[1..]) {
            if !shared.stop.load(Ordering::Acquire) {
                set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
            }
            return;
        }

        let header = match decode_header(&header_buf) {
            Ok(h) => h,
            Err(msg) => {
                set_status(&shared, StreamStatus::Failed(msg.into()), &wake);
                return;
            }
        };

        let mut jpeg = vec![0u8; header.jpeg_len];
        if !jpeg.is_empty()
            && let Err(err) = stream.read_exact(&mut jpeg)
        {
            if !shared.stop.load(Ordering::Acquire) {
                set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
            }
            return;
        }

        if header.flags & FLAG_HEARTBEAT != 0 {
            continue;
        }
        if jpeg.len() < 4 || jpeg[0] != 0xff || jpeg[1] != 0xd8 {
            continue;
        }
        let spec = *shared
            .desired
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match limiter.check(Instant::now(), jpeg.len(), spec.max_fps) {
            RateVerdict::Accept => {}
            RateVerdict::Drop => continue,
            RateVerdict::Flood => {
                shared.shutdown();
                set_status(
                    &shared,
                    StreamStatus::Failed("stream frame rate exceeded safe budget".into()),
                    &wake,
                );
                return;
            }
        }
        let Some((encoded_width, _)) =
            validate_jpeg_dimensions(&jpeg, (header.screen_w, header.screen_h))
        else {
            shared.shutdown();
            set_status(
                &shared,
                StreamStatus::Failed("stream frame dimensions exceed safe bounds".into()),
                &wake,
            );
            return;
        };

        seq = seq.wrapping_add(1);
        let image = Arc::new(Image::from_bytes(ImageFormat::Jpeg, jpeg.clone()));
        let frame = Arc::new(StreamFrame {
            hash: format!("{:016x}", header.hash),
            width: header.screen_w,
            height: header.screen_h,
            encoded_width,
            encoded_quality: spec.quality,
            jpeg: Arc::<[u8]>::from(jpeg),
            image,
            seq,
            received_at: Instant::now(),
        });
        *shared.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(frame);
        let _ = wake.try_send(());
    }

    shared.shutdown();
    set_status(&shared, StreamStatus::Stopped, &wake);
}

#[cfg(target_os = "macos")]
fn set_status(
    shared: &Arc<SharedState>,
    status: StreamStatus,
    wake: &std::sync::mpsc::SyncSender<()>,
) {
    *shared.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
    let _ = wake.try_send(());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_viewer_specs_using_maximum_demand() {
        let desktop = StreamSpec::new(960, 65, 20);
        let phone = StreamSpec::new(480, 45, 2);
        let merged = StreamSpec::merge([phone, desktop]);
        assert_eq!(merged, Some(StreamSpec::new(960, 65, 20)));
    }

    #[test]
    fn encodes_shcf_config_and_clamps_bounds() {
        let packet = encode_config(StreamSpec {
            width: 5000,
            quality: 5,
            max_fps: 99,
        });
        assert_eq!(&packet[0..4], b"SHCF");
        assert_eq!(
            u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]),
            1920
        );
        assert_eq!(packet[8], 20);
        assert_eq!(packet[9], 30);
        assert_eq!(&packet[10..12], &[0, 0]);
    }

    #[test]
    fn decodes_valid_shfm_frame_and_heartbeat_headers() {
        let mut raw = [0u8; HEADER_LEN];
        raw[0..4].copy_from_slice(&FRAME_MAGIC);
        raw[4..8].copy_from_slice(&1440u32.to_be_bytes());
        raw[8..12].copy_from_slice(&900u32.to_be_bytes());
        raw[12..20].copy_from_slice(&0x0123_4567_89ab_cdefu64.to_be_bytes());
        raw[20..24].copy_from_slice(&0u32.to_be_bytes());
        raw[24..28].copy_from_slice(&4096u32.to_be_bytes());

        let parsed = decode_header(&raw).expect("valid frame header");
        assert_eq!(
            parsed,
            FrameHeader {
                screen_w: 1440,
                screen_h: 900,
                hash: 0x0123_4567_89ab_cdef,
                flags: 0,
                jpeg_len: 4096,
            }
        );

        // Heartbeat with 0 JPEG bytes is valid.
        raw[20..24].copy_from_slice(&FLAG_HEARTBEAT.to_be_bytes());
        raw[24..28].copy_from_slice(&0u32.to_be_bytes());
        let hb = decode_header(&raw).expect("valid heartbeat header");
        assert_eq!(hb.flags, FLAG_HEARTBEAT);
        assert_eq!(hb.jpeg_len, 0);

        // Bad magic is rejected.
        raw[0..4].copy_from_slice(b"NOPE");
        assert!(decode_header(&raw).is_err());

        // Oversized payload is rejected.
        raw[0..4].copy_from_slice(&FRAME_MAGIC);
        raw[20..24].copy_from_slice(&0u32.to_be_bytes());
        raw[24..28].copy_from_slice(&(MAX_STREAM_JPEG_BYTES as u32 + 1).to_be_bytes());
        assert!(decode_header(&raw).is_err());

        // Oversized screen dimensions are rejected.
        raw[4..8].copy_from_slice(&(MAX_SCREEN_DIMENSION + 1).to_be_bytes());
        raw[24..28].copy_from_slice(&128u32.to_be_bytes());
        assert!(decode_header(&raw).is_err());
    }

    #[test]
    fn rejects_stream_jpegs_exceeding_screen_or_decoder_bounds() {
        use image::{RgbImage, codecs::jpeg::JpegEncoder};

        let mut base = Vec::new();
        JpegEncoder::new_with_quality(&mut base, 50)
            .encode_image(&RgbImage::new(320, 200))
            .expect("encode base jpeg");
        assert_eq!(
            validate_jpeg_dimensions(&base, (1440, 900)),
            Some((320, 200))
        );

        // Patch the real SOF0 marker dimensions to test oversized JPEGs without allocating pixels.
        let sof_pos = base
            .windows(2)
            .position(|w| w == [0xff, 0xc0])
            .expect("SOF0 marker");
        let patched = |w: u16, h: u16| -> Vec<u8> {
            let mut buf = base.clone();
            buf[sof_pos + 5..sof_pos + 7].copy_from_slice(&h.to_be_bytes());
            buf[sof_pos + 7..sof_pos + 9].copy_from_slice(&w.to_be_bytes());
            buf
        };

        assert_eq!(
            validate_jpeg_dimensions(&patched(960, 600), (1440, 900)),
            Some((960, 600))
        );
        // Exceeds announced screen dimensions.
        assert_eq!(
            validate_jpeg_dimensions(&patched(1600, 900), (1440, 900)),
            None
        );
        // Decompression bomb exceeding host cap even if screen claims large size.
        assert_eq!(
            validate_jpeg_dimensions(&patched(8000, 8000), (16000, 16000)),
            None
        );
        // Exceeds total pixel budget (4096 * 4096 > 4096 * 2560).
        assert_eq!(
            validate_jpeg_dimensions(&patched(4096, 4096), (5120, 5120)),
            None
        );
    }

    #[test]
    fn rate_limiter_drops_excess_fps_and_closes_on_flood() {
        let start = Instant::now();
        let mut limiter = StreamRateLimiter::new(start);

        // First frame accepted; immediate follow-up inside 1/20s window dropped.
        assert_eq!(limiter.check(start, 100_000, 20), RateVerdict::Accept);
        assert_eq!(
            limiter.check(start + Duration::from_millis(5), 100_000, 20),
            RateVerdict::Drop
        );
        // Frame after nominal interval accepted.
        assert_eq!(
            limiter.check(start + Duration::from_millis(55), 100_000, 20),
            RateVerdict::Accept
        );

        // Flooding 4 MiB frames rapidly trips the byte-rate flood guard.
        let mut flood_limiter = StreamRateLimiter::new(start);
        let mut flooded = false;
        for step in 0..12u64 {
            if flood_limiter.check(
                start + Duration::from_millis(step * 50),
                MAX_STREAM_JPEG_BYTES,
                20,
            ) == RateVerdict::Flood
            {
                flooded = true;
                break;
            }
        }
        assert!(flooded);
    }
}
