#![allow(clippy::unwrap_used)]
use super::*;
use std::os::unix::net::UnixListener;
use std::sync::atomic::AtomicUsize;

/// A session, and the last picture it showed with its number.
struct Watched {
    session: Session,
    latest: Arc<Mutex<Option<(Frame, u64)>>>,
}

impl Watched {
    fn start(sock: PathBuf, on_frame: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let latest = Arc::new(Mutex::new(None));
        let shown = Arc::clone(&latest);
        let mut seq = 0;
        let session = Session::start(
            sock,
            move |frame| {
                seq += 1;
                if let Ok(mut shown) = shown.lock() {
                    *shown = Some((frame, seq));
                }
                on_frame();
            },
            || {},
        )?;
        Ok(Self { session, latest })
    }

    fn frame(&self) -> Option<(u16, u16, u64)> {
        let latest = self.latest.lock().ok()?;
        latest
            .as_ref()
            .map(|(frame, seq)| (frame.width, frame.height, *seq))
    }
}

impl std::ops::Deref for Watched {
    type Target = Session;

    fn deref(&self) -> &Session {
        &self.session
    }
}

fn server_handshake(s: &mut UnixStream, width: u16, height: u16) -> std::io::Result<()> {
    s.write_all(b"RFB 003.008\n")?;
    let mut client_ver = [0u8; 12];
    s.read_exact(&mut client_ver)?;
    s.write_all(&[1, 1])?; // 1 security type: None
    let mut chosen = [0u8; 1];
    s.read_exact(&mut chosen)?;
    s.write_all(&0u32.to_be_bytes())?; // SecurityResult OK
    let mut shared = [0u8; 1];
    s.read_exact(&mut shared)?;

    let mut init = vec![0u8; 26];
    init[0..2].copy_from_slice(&width.to_be_bytes());
    init[2..4].copy_from_slice(&height.to_be_bytes());
    init[20..24].copy_from_slice(&2u32.to_be_bytes());
    init[24..26].copy_from_slice(b"vm");
    s.write_all(&init)?;
    s.flush()?;

    // Read SetPixelFormat (20) + SetEncodings (4 + 4*4 = 20).
    let mut setup = [0u8; 40];
    s.read_exact(&mut setup)?;
    Ok(())
}

/// Reads a single 10-byte `FramebufferUpdateRequest` and returns
/// `(incremental, x, y, width, height)`.
fn read_update_request(s: &mut UnixStream) -> std::io::Result<(bool, u16, u16, u16, u16)> {
    let mut req = [0u8; 10];
    s.read_exact(&mut req)?;
    assert_eq!(req[0], 3, "expected FramebufferUpdateRequest (type 3)");
    Ok((
        req[1] != 0,
        u16::from_be_bytes([req[2], req[3]]),
        u16::from_be_bytes([req[4], req[5]]),
        u16::from_be_bytes([req[6], req[7]]),
        u16::from_be_bytes([req[8], req[9]]),
    ))
}

fn send_pseudo_rect(s: &mut UnixStream, w: u16, h: u16, encoding: i32) -> std::io::Result<()> {
    let mut update = Vec::with_capacity(16);
    update.push(0); // FramebufferUpdate
    update.push(0);
    update.extend_from_slice(&1u16.to_be_bytes());
    update.extend_from_slice(&0u16.to_be_bytes());
    update.extend_from_slice(&0u16.to_be_bytes());
    update.extend_from_slice(&w.to_be_bytes());
    update.extend_from_slice(&h.to_be_bytes());
    update.extend_from_slice(&encoding.to_be_bytes());
    s.write_all(&update)?;
    s.flush()
}

fn send_raw_rect(
    s: &mut UnixStream,
    width: u16,
    height: u16,
    bgra: [u8; 4],
) -> std::io::Result<()> {
    let pixels = usize::from(width).saturating_mul(usize::from(height));
    let mut update = Vec::with_capacity(16 + pixels * 4);
    update.push(0); // FramebufferUpdate
    update.push(0);
    update.extend_from_slice(&1u16.to_be_bytes());
    update.extend_from_slice(&0u16.to_be_bytes());
    update.extend_from_slice(&0u16.to_be_bytes());
    update.extend_from_slice(&width.to_be_bytes());
    update.extend_from_slice(&height.to_be_bytes());
    update.extend_from_slice(&ENC_RAW.to_be_bytes());
    for _ in 0..pixels {
        update.extend_from_slice(&bgra);
    }
    s.write_all(&update)?;
    s.flush()
}

#[test]
fn decodes_raw_bgra_frame_and_sends_pointer_input() {
    let dir = tempfile::tempdir().ok();
    let Some(dir) = dir else { return };
    let sock = dir.path().join("display.sock");
    let listener = UnixListener::bind(&sock).ok();
    let Some(listener) = listener else { return };

    let server = thread::spawn(move || {
        let Ok((mut s, _)) = listener.accept() else {
            return;
        };
        if server_handshake(&mut s, 2, 2).is_err() {
            return;
        }
        let Ok((inc, _, _, w, h)) = read_update_request(&mut s) else {
            return;
        };
        assert!(!inc);
        assert_eq!((w, h), (2, 2));
        let _ = send_raw_rect(&mut s, 2, 2, [0xFF, 0x10, 0x20, 0x00]);
        thread::sleep(Duration::from_millis(100));
    });

    let notified = Arc::new(AtomicBool::new(false));
    let notified_cb = notified.clone();
    let session = Watched::start(sock, move || {
        notified_cb.store(true, Ordering::Relaxed);
    });
    assert!(session.is_ok());
    let Ok(session) = session else { return };
    session.mark_drawn();

    let deadline = Instant::now() + Duration::from_secs(3);
    while !notified.load(Ordering::Relaxed) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(session.frame(), Some((2, 2, 1)));
    session.send_input(Input::Pointer {
        x: 1,
        y: 1,
        button_mask: 1,
    });
    session.close();
    let _ = server.join();
}

#[test]
fn slow_handshake_past_active_window_still_delivers_first_frame() {
    let dir = tempfile::tempdir().ok();
    let Some(dir) = dir else { return };
    let sock = dir.path().join("slow.sock");
    let listener = UnixListener::bind(&sock).ok();
    let Some(listener) = listener else { return };

    let server = thread::spawn(move || {
        let Ok((mut s, _)) = listener.accept() else {
            return;
        };
        // Delay longer than ACTIVE_WINDOW before completing the handshake.
        thread::sleep(ACTIVE_WINDOW + Duration::from_millis(80));
        if server_handshake(&mut s, 2, 2).is_err() {
            return;
        }
        let Ok((inc, _, _, _, _)) = read_update_request(&mut s) else {
            return;
        };
        assert!(!inc);
        let _ = send_raw_rect(&mut s, 2, 2, [0x11, 0x22, 0x33, 0x00]);
        thread::sleep(Duration::from_millis(50));
    });

    let notified = Arc::new(AtomicBool::new(false));
    let notified_cb = notified.clone();
    let session = Watched::start(sock, move || {
        notified_cb.store(true, Ordering::Relaxed);
    });
    let Ok(session) = session else { return };
    // Tab draws once while connecting, before the slow handshake finishes.
    session.mark_drawn();

    let deadline = Instant::now() + Duration::from_secs(3);
    while !notified.load(Ordering::Relaxed) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(notified.load(Ordering::Relaxed));
    assert!(session.frame().is_some());
    session.close();
    let _ = server.join();
}

/// Reproduces QEMU's live `-vnc unix:<display.sock>,lossy=off` startup wire
/// sequence where the first `FramebufferUpdate` contains only the
/// `ENC_QEMU_EXTENDED_KEY (-258)` pseudo-rectangle and zero pixel rectangles.
/// Verifies `Session` does not stall past `ACTIVE_WINDOW`, keeps requesting
/// `incremental = false` until pixels arrive, publishes the frame, switches to
/// `incremental = true`, and uses QEMU Extended Key events for subsequent keys.
#[test]
fn recovers_from_qemu_initial_extended_key_pseudo_rect_past_active_window() {
    let dir = tempfile::tempdir().ok();
    let Some(dir) = dir else { return };
    let sock = dir.path().join("qemu-258.sock");
    let listener = UnixListener::bind(&sock).ok();
    let Some(listener) = listener else { return };

    let saw_requests = Arc::new(Mutex::new(Vec::<(bool, u16, u16)>::new()));
    let saw_extended_key = Arc::new(AtomicBool::new(false));
    let saw_requests_bg = saw_requests.clone();
    let saw_extended_key_bg = saw_extended_key.clone();

    let server = thread::spawn(move || {
        let Ok((mut s, _)) = listener.accept() else {
            return;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        if server_handshake(&mut s, 16, 12).is_err() {
            return;
        }

        // 1st request: must be non-incremental (16x12).
        let Ok((inc1, _, _, w1, h1)) = read_update_request(&mut s) else {
            return;
        };
        if let Ok(mut guard) = saw_requests_bg.lock() {
            guard.push((inc1, w1, h1));
        }
        // Sleep past ACTIVE_WINDOW before sending QEMU's -258 pseudo-rect so
        // `is_recently_drawn` has already expired when the pseudo-rect lands.
        thread::sleep(ACTIVE_WINDOW + Duration::from_millis(80));
        if send_pseudo_rect(&mut s, 0, 0, ENC_QEMU_EXTENDED_KEY).is_err() {
            return;
        }

        // 2nd request: must arrive automatically without another mark_drawn()
        // and MUST still be non-incremental (incremental = false).
        let Ok((inc2, _, _, w2, h2)) = read_update_request(&mut s) else {
            return;
        };
        if let Ok(mut guard) = saw_requests_bg.lock() {
            guard.push((inc2, w2, h2));
        }
        if send_raw_rect(&mut s, 16, 12, [0xAA, 0xBB, 0xCC, 0x00]).is_err() {
            return;
        }

        // Read client messages until we observe both the incremental=true
        // follow-up update request and the QEMU Extended Key event (type 255).
        let mut saw_inc = false;
        let mut saw_key = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while (!saw_inc || !saw_key) && Instant::now() < deadline {
            let mut msg_type = [0u8; 1];
            if s.read_exact(&mut msg_type).is_err() {
                break;
            }
            match msg_type[0] {
                3 => {
                    let mut rest = [0u8; 9];
                    if s.read_exact(&mut rest).is_err() {
                        break;
                    }
                    let inc = rest[0] != 0;
                    let w = u16::from_be_bytes([rest[5], rest[6]]);
                    let h = u16::from_be_bytes([rest[7], rest[8]]);
                    if let Ok(mut guard) = saw_requests_bg.lock() {
                        guard.push((inc, w, h));
                    }
                    saw_inc = true;
                }
                255 => {
                    let mut rest = [0u8; 11];
                    if s.read_exact(&mut rest).is_err() {
                        break;
                    }
                    // Submessage 0 = QEMU Extended Key Event, down = 1, keysym = 'a', scancode = 0x1E.
                    assert_eq!(rest[0], 0);
                    assert_eq!(u16::from_be_bytes([rest[1], rest[2]]), 1);
                    assert_eq!(
                        u32::from_be_bytes([rest[3], rest[4], rest[5], rest[6]]),
                        b'a' as u32
                    );
                    assert_eq!(
                        u32::from_be_bytes([rest[7], rest[8], rest[9], rest[10]]),
                        0x1E
                    );
                    saw_extended_key_bg.store(true, Ordering::Relaxed);
                    saw_key = true;
                }
                _ => break,
            }
        }
    });

    let frame_count = Arc::new(AtomicUsize::new(0));
    let frame_count_cb = frame_count.clone();
    let session = Watched::start(sock, move || {
        frame_count_cb.fetch_add(1, Ordering::Relaxed);
    });
    assert!(session.is_ok());
    let Ok(session) = session else { return };
    // Tab renders once while connecting; no further redraws happen until on_frame fires.
    session.mark_drawn();

    let deadline = Instant::now() + Duration::from_secs(3);
    while frame_count.load(Ordering::Relaxed) == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(frame_count.load(Ordering::Relaxed), 1);
    assert_eq!(session.frame(), Some((16, 12, 1)));

    // Trigger next poll and verify QEMU Extended Key event encoding is active.
    session.mark_drawn();
    session.send_input(Input::Key {
        keysym: b'a' as u32,
        xt_scancode: Some(0x1E),
        down: true,
    });

    let key_deadline = Instant::now() + Duration::from_secs(3);
    while !saw_extended_key.load(Ordering::Relaxed) && Instant::now() < key_deadline {
        thread::sleep(Duration::from_millis(10));
    }
    session.close();
    let _ = server.join();

    let requests = saw_requests
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();
    assert!(
        requests.len() >= 3,
        "expected >= 3 update requests, got {requests:?}"
    );
    assert_eq!(requests[0], (false, 16, 12));
    assert_eq!(requests[1], (false, 16, 12));
    assert_eq!(requests[2], (true, 16, 12));
    assert!(saw_extended_key.load(Ordering::Relaxed));
}

/// Verifies that a `DesktopSize (-223)` pseudo-rectangle with no pixel rect
/// does not publish a blank resized framebuffer, immediately requests a
/// non-incremental full refresh at the new dimensions (even past `ACTIVE_WINDOW`),
/// and switches back to `incremental = true` once pixels arrive.
#[test]
fn desktop_size_resize_triggers_non_incremental_refresh_without_blank_frame() {
    let dir = tempfile::tempdir().ok();
    let Some(dir) = dir else { return };
    let sock = dir.path().join("resize.sock");
    let listener = UnixListener::bind(&sock).ok();
    let Some(listener) = listener else { return };

    let saw_requests = Arc::new(Mutex::new(Vec::<(bool, u16, u16)>::new()));
    let saw_requests_bg = saw_requests.clone();
    let (resize_sent_tx, resize_sent_rx) = mpsc::channel::<()>();
    let (release_pixels_tx, release_pixels_rx) = mpsc::channel::<()>();

    let server = thread::spawn(move || {
        let Ok((mut s, _)) = listener.accept() else {
            return;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        if server_handshake(&mut s, 8, 8).is_err() {
            return;
        }

        // 1st request: initial 8x8 non-incremental.
        let Ok((inc1, _, _, w1, h1)) = read_update_request(&mut s) else {
            return;
        };
        if let Ok(mut g) = saw_requests_bg.lock() {
            g.push((inc1, w1, h1));
        }
        if send_raw_rect(&mut s, 8, 8, [0x01, 0x02, 0x03, 0x00]).is_err() {
            return;
        }

        // 2nd request: incremental 8x8 -> reply with DesktopSize (12x10) only,
        // after sleeping past ACTIVE_WINDOW.
        let Ok((inc2, _, _, w2, h2)) = read_update_request(&mut s) else {
            return;
        };
        if let Ok(mut g) = saw_requests_bg.lock() {
            g.push((inc2, w2, h2));
        }
        thread::sleep(ACTIVE_WINDOW + Duration::from_millis(60));
        if send_pseudo_rect(&mut s, 12, 10, ENC_DESKTOP_SIZE).is_err() {
            return;
        }

        // 3rd request: MUST be non-incremental at new 12x10 dimensions.
        let Ok((inc3, _, _, w3, h3)) = read_update_request(&mut s) else {
            return;
        };
        if let Ok(mut g) = saw_requests_bg.lock() {
            g.push((inc3, w3, h3));
        }
        let _ = resize_sent_tx.send(());
        let _ = release_pixels_rx.recv_timeout(Duration::from_secs(3));

        if send_raw_rect(&mut s, 12, 10, [0x44, 0x55, 0x66, 0x00]).is_err() {
            return;
        }

        // 4th request: incremental 12x10 after pixels published.
        if let Ok((inc4, _, _, w4, h4)) = read_update_request(&mut s)
            && let Ok(mut g) = saw_requests_bg.lock()
        {
            g.push((inc4, w4, h4));
        }
    });

    let frame_count = Arc::new(AtomicUsize::new(0));
    let frame_count_cb = frame_count.clone();
    let session = Watched::start(sock, move || {
        frame_count_cb.fetch_add(1, Ordering::Relaxed);
    });
    let Ok(session) = session else { return };
    session.mark_drawn();

    // Wait for initial 8x8 frame.
    let deadline = Instant::now() + Duration::from_secs(3);
    while frame_count.load(Ordering::Relaxed) < 1 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let first = session.frame();
    assert_eq!(first, Some((8, 8, 1)));

    // Trigger incremental poll; server responds with DesktopSize(12x10) only.
    session.mark_drawn();
    assert!(resize_sent_rx.recv_timeout(Duration::from_secs(3)).is_ok());

    // Before resized pixels arrive, NO blank 12x10 frame may have been published!
    assert_eq!(frame_count.load(Ordering::Relaxed), 1);
    assert_eq!(session.frame(), Some((8, 8, 1)));

    // Release resized pixels and wait for frame #2.
    let _ = release_pixels_tx.send(());
    let deadline2 = Instant::now() + Duration::from_secs(3);
    while frame_count.load(Ordering::Relaxed) < 2 && Instant::now() < deadline2 {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(session.frame(), Some((12, 10, 2)));

    // Next mark_drawn should poll incrementally at 12x10.
    session.mark_drawn();
    let deadline3 = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline3 {
        if saw_requests.lock().ok().is_some_and(|g| g.len() >= 4) {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }

    session.close();
    let _ = server.join();

    let requests = saw_requests
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();
    assert_eq!(
        requests,
        vec![(false, 8, 8), (true, 8, 8), (false, 12, 10), (true, 12, 10),]
    );
}

/// Reads one update of one rectangle into a 2x2 screen of `buffer`.
fn update(rect: [u16; 4], encoding: i32, body: &[u8], buffer: &mut Vec<u8>) -> bool {
    let (mut server, mut client) = UnixStream::pair().unwrap();
    let mut message = vec![0, 0, 1];
    for part in rect {
        message.extend_from_slice(&part.to_be_bytes());
    }
    message.extend_from_slice(&encoding.to_be_bytes());
    message.extend_from_slice(body);
    server.write_all(&message).unwrap();
    drop(server);
    read_framebuffer_update(&mut client, &mut 2, &mut 2, buffer, &mut false).is_ok()
}

#[test]
fn a_rectangle_larger_than_the_screen_takes_no_more_memory_than_it() {
    let pixels = |values: [u8; 4]| values.map(|v| [v, v, v, 0xFF]).concat();
    let before = pixels([1, 2, 3, 4]);
    // Copies what there is, from the second column to the first.
    let mut screen = before.clone();
    let from = [0, 1, 0, 0];
    assert!(update(
        [0, 0, u16::MAX, u16::MAX],
        ENC_COPY_RECT,
        &from,
        &mut screen
    ));
    assert_eq!(screen, pixels([2, 2, 4, 4]));
    let mut screen = before.clone();
    let outside = [0, 9, 0, 9];
    assert!(update([0, 0, 1, 1], ENC_COPY_RECT, &outside, &mut screen));
    assert_eq!(screen, before);
    // Sixteen GB announced, none sent.
    assert!(!update(
        [0, 0, u16::MAX, u16::MAX],
        ENC_RAW,
        &[],
        &mut screen
    ));
}

#[test]
fn a_raw_rectangle_read_in_parts_is_whole_and_cut_to_the_screen() {
    // Rows far wider than a part's share, of which the screen has two pixels.
    let (width, rows) = (u16::MAX, 5u16);
    let mut body = Vec::new();
    for row in 0..rows {
        body.extend((0..width).flat_map(|_| [row as u8 + 1; 4]));
    }
    let (mut server, mut client) = UnixStream::pair().unwrap();
    let sent = thread::spawn(move || {
        let mut message = vec![0, 0, 1];
        for part in [0, 0, width, rows] {
            message.extend_from_slice(&part.to_be_bytes());
        }
        message.extend_from_slice(&ENC_RAW.to_be_bytes());
        message.extend_from_slice(&body);
        server.write_all(&message).unwrap();
    });
    let mut screen = allocate_framebuffer(2, 5);
    read_framebuffer_update(&mut client, &mut 2, &mut 5, &mut screen, &mut false).unwrap();
    sent.join().unwrap();
    let blue: Vec<u8> = screen.iter().step_by(4).copied().collect();
    assert_eq!(blue, [1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
}

#[test]
fn a_connection_that_closes_says_so() {
    let Ok(dir) = tempfile::tempdir() else { return };
    let sock = dir.path().join("gone.sock");
    let Ok(listener) = UnixListener::bind(&sock) else {
        return;
    };
    let server = thread::spawn(move || drop(listener.accept()));
    let (over, ended) = mpsc::channel();
    let session = Session::start(
        sock,
        |_| {},
        move || {
            let _ = over.send(());
        },
    );
    let Ok(session) = session else { return };
    assert!(ended.recv_timeout(Duration::from_secs(3)).is_ok());
    assert!(session.has_ended());
    let _ = server.join();
}
