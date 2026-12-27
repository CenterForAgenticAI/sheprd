#![allow(clippy::expect_used)]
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
        2560
    );
    assert_eq!(packet[8], 20);
    assert_eq!(packet[9], 60);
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

    // Heartbeat carrying a non-zero payload is rejected.
    raw[24..28].copy_from_slice(&16u32.to_be_bytes());
    assert!(decode_header(&raw).is_err());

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
fn rate_limiter_defers_excess_fps_handles_eco_switch_and_closes_on_flood() {
    let mut limiter = StreamRateLimiter::new(Duration::ZERO, 20);

    // First frame accepted; immediate follow-up inside 1/20s window deferred (not dropped).
    assert_eq!(
        limiter.check(Duration::ZERO, 100_000, 20),
        RateVerdict::Accept
    );
    assert_eq!(
        limiter.check(Duration::from_millis(5), 100_000, 20),
        RateVerdict::Defer
    );
    assert!(limiter.time_until_ready(Duration::from_millis(5), 20) > Duration::ZERO);
    assert_eq!(
        limiter.time_until_ready(Duration::from_millis(55), 20),
        Duration::ZERO
    );

    // Switching from Live (20 fps) to Eco (2 fps) after 15 valid frames in the
    // same second must NOT falsely disconnect with Flood.
    let mut switch_limiter = StreamRateLimiter::new(Duration::ZERO, 20);
    for i in 0..15u64 {
        assert_eq!(
            switch_limiter.check(Duration::from_millis(i * 50), 50_000, 20),
            RateVerdict::Accept
        );
    }
    assert_ne!(
        switch_limiter.check(Duration::from_millis(800), 50_000, 2),
        RateVerdict::Flood
    );

    // Flooding 4 MiB frames rapidly trips the byte-rate flood guard.
    let mut flood_limiter = StreamRateLimiter::new(Duration::ZERO, 20);
    let mut flooded = false;
    for step in 0..12u64 {
        if flood_limiter.check(Duration::from_millis(step * 50), MAX_STREAM_JPEG_BYTES, 20)
            == RateVerdict::Flood
        {
            flooded = true;
            break;
        }
    }
    assert!(flooded);

    // Flooding 0-payload heartbeats rapidly also trips the frame-rate flood guard.
    let mut hb_limiter = StreamRateLimiter::new(Duration::ZERO, 2);
    let mut hb_flooded = false;
    for step in 0..20u64 {
        if !hb_limiter.record_budget(Duration::from_millis(step * 10), HEADER_LEN, 2) {
            hb_flooded = true;
            break;
        }
    }
    assert!(hb_flooded);
}

#[test]
fn only_a_linux_stream_still_waiting_for_its_first_frame_falls_back_on_timeout() {
    assert!(poll_after_timeout(Some(GuestOs::Linux), 0, 0));
    // A reconnect can inherit the last stream's frame.
    assert!(poll_after_timeout(Some(GuestOs::Linux), 7, 7));
    assert!(!poll_after_timeout(Some(GuestOs::Linux), 7, 8));
    assert!(!poll_after_timeout(Some(GuestOs::Macos), 0, 0));
    assert!(!poll_after_timeout(None, 0, 0));
}

#[test]
fn slow_linux_streams_can_recover_without_a_vm_restart() {
    let mut hub = StreamHub::default();
    let now = Instant::now();
    hub.remember_fallback("ubuntu", Some(GuestOs::Linux), now);
    hub.remember_fallback("mac", Some(GuestOs::Macos), now);
    assert!(hub.use_polling("ubuntu", now));
    assert!(!hub.use_polling("other", now));
    let later = now + Duration::from_secs(61);
    assert!(!hub.use_polling("ubuntu", later));
    assert!(hub.use_polling("mac", later));
}

#[gpui::test]
fn stream_frames_only_render_live_subscribed_surfaces(cx: &mut gpui::TestAppContext) {
    use crate::redraw::Counters;
    use crate::sidebar::layout_tests::fixture_window;
    struct Leases(HashMap<String, ViewerLease>);
    impl Global for Leases {}
    Counters::enable(cx);
    let (view, _) = cx.add_window_view(fixture_window);
    let (other, _) = cx.add_window_view(fixture_window);
    let active = view.read_with(cx, |view, _| view.surface_signal.downgrade());
    let expired = other.read_with(cx, |view, _| view.surface_signal.downgrade());
    let now = Instant::now();
    let live = now + Duration::from_secs(30);
    let lease = |surface, expires_at| ViewerLease {
        surface,
        expires_at,
        spec: StreamSpec::new(960, 65, 20),
    };
    cx.set_global(Leases(HashMap::from([
        ("phone".into(), lease(None, live)),
        ("expired".into(), lease(Some(expired), now)),
    ])));
    let wake = |cx: &mut gpui::TestAppContext| {
        cx.update(|cx| {
            redraw_viewers(cx, "request.vm_stream", |cx| Some(&cx.global::<Leases>().0));
        })
    };
    let renders = |cx: &mut gpui::TestAppContext| cx.update(|cx| Counters::get(cx, "render.body"));
    let before = renders(cx);
    wake(cx);
    assert_eq!(renders(cx), before);
    cx.update(|cx| {
        let leases = &mut cx.global_mut::<Leases>().0;
        leases.insert("left".into(), lease(Some(active.clone()), live));
        leases.insert("right".into(), lease(Some(active), live));
    });
    wake(cx);
    cx.update(|cx| {
        assert_eq!(Counters::get(cx, "skip.stream"), 1);
        assert_eq!(Counters::get(cx, "request.vm_stream"), 1);
    });
    assert_eq!(renders(cx), before + 1);
}

/// Gives machine `name` a stream at `status` whose viewer `viewer` has let its
/// lease lapse, and that may reopen after `retry`.
#[cfg(target_os = "macos")]
pub(crate) fn seed_lapsed(
    viewer: &str,
    name: &str,
    status: StreamStatus,
    retry: Option<Instant>,
    cx: &mut App,
) {
    let now = Instant::now();
    let spec = StreamSpec::new(960, 65, 20);
    let shared = Arc::new(SharedState::new(spec, now));
    *shared.status.lock().expect("status lock") = status;
    let lease = ViewerLease {
        spec,
        expires_at: now,
        surface: None,
    };
    let hub = cx.default_global::<StreamHub>();
    hub.running.push(name.to_owned());
    hub.streams.insert(
        name.to_owned(),
        MachineStream {
            shared,
            viewers: HashMap::from([(viewer.to_owned(), lease)]),
            retry_after: retry,
        },
    );
}

/// The stream's status, and whether `viewer` holds a live lease on it.
#[cfg(target_os = "macos")]
pub(crate) fn lease_state(viewer: &str, name: &str, cx: &App) -> Option<(StreamStatus, bool)> {
    let stream = cx.global::<StreamHub>().streams.get(name)?;
    let live = stream
        .viewers
        .get(viewer)
        .is_some_and(|lease| lease.expires_at > Instant::now());
    Some((stream.shared.snapshot().status, live))
}

#[cfg(target_os = "macos")]
pub(crate) fn allow_retry(name: &str, cx: &mut App) {
    if let Some(stream) = cx.global_mut::<StreamHub>().streams.get_mut(name) {
        stream.retry_after = None;
    }
}
