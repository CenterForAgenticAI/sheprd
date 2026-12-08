#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use gpui::{
    Context, InteractiveElement as _, IntoElement, Render, Styled as _, TestAppContext, div,
};
use std::{
    cell::RefCell,
    error::Error as _,
    io::IoSlice,
    num::NonZeroU32,
    ptr::NonNull,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
use wry::raw_window_handle::{
    AppKitWindowHandle, RawWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
};
use x11rb::{
    connection::{
        Connection, DiscardMode, ReplyOrError, RequestConnection, RequestKind, SequenceNumber,
    },
    cookie::{Cookie, CookieWithFds, VoidCookie},
    errors::{ConnectionError, ParseError, ReplyError, ReplyOrIdError},
    protocol::{
        Event,
        xproto::{
            BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ButtonPressEvent, ButtonReleaseEvent,
            EventMask, KeyButMask, MOTION_NOTIFY_EVENT, Motion, MotionNotifyEvent, Setup,
        },
    },
    utils::RawFdContainer,
    x11_utils::{ExtensionInformation, TryParse, X11Error as X11WireError},
};

#[derive(Debug, Clone)]
struct RecordedRequest {
    opcode: u8,
    bytes: Vec<u8>,
}

struct MockX11Connection {
    next_seq: AtomicU64,
    requests: RefCell<Vec<RecordedRequest>>,
    flushes: RefCell<usize>,
    checked_seqs: RefCell<Vec<SequenceNumber>>,
    translate_dst: (i16, i16),
    fail_translate: bool,
    fail_send_check: bool,
}

impl MockX11Connection {
    fn new(translate_dst: (i16, i16)) -> Self {
        Self {
            next_seq: AtomicU64::new(1),
            requests: RefCell::new(Vec::new()),
            flushes: RefCell::new(0),
            checked_seqs: RefCell::new(Vec::new()),
            translate_dst,
            fail_translate: false,
            fail_send_check: false,
        }
    }

    fn record(&self, bufs: &[IoSlice<'_>]) -> SequenceNumber {
        let mut bytes = Vec::new();
        for slice in bufs {
            bytes.extend_from_slice(slice);
        }
        let opcode = bytes.first().copied().unwrap_or(0);
        self.requests
            .borrow_mut()
            .push(RecordedRequest { opcode, bytes });
        self.next_seq.fetch_add(1, Ordering::Relaxed)
    }

    fn bad_window_error() -> ReplyError {
        ReplyError::X11Error(X11WireError {
            error_kind: x11rb::protocol::ErrorKind::Window,
            error_code: 3,
            sequence: 1,
            bad_value: 0x0040_0007,
            minor_opcode: 0,
            major_opcode: 40,
            extension_name: None,
            request_name: None,
        })
    }
}

impl RequestConnection for MockX11Connection {
    type Buf = Vec<u8>;

    fn send_request_with_reply<R>(
        &self,
        bufs: &[IoSlice<'_>],
        _fds: Vec<RawFdContainer>,
    ) -> Result<Cookie<'_, Self, R>, ConnectionError>
    where
        R: TryParse,
    {
        let seq = self.record(bufs);
        Ok(Cookie::new(self, seq))
    }

    fn send_request_with_reply_with_fds<R>(
        &self,
        bufs: &[IoSlice<'_>],
        _fds: Vec<RawFdContainer>,
    ) -> Result<CookieWithFds<'_, Self, R>, ConnectionError>
    where
        R: x11rb::x11_utils::TryParseFd,
    {
        let seq = self.record(bufs);
        Ok(CookieWithFds::new(self, seq))
    }

    fn send_request_without_reply(
        &self,
        bufs: &[IoSlice<'_>],
        _fds: Vec<RawFdContainer>,
    ) -> Result<VoidCookie<'_, Self>, ConnectionError> {
        let seq = self.record(bufs);
        Ok(VoidCookie::new(self, seq))
    }

    fn discard_reply(&self, _sequence: SequenceNumber, _kind: RequestKind, _mode: DiscardMode) {}

    fn prefetch_extension_information(
        &self,
        _extension_name: &'static str,
    ) -> Result<(), ConnectionError> {
        Ok(())
    }

    fn extension_information(
        &self,
        _extension_name: &'static str,
    ) -> Result<Option<ExtensionInformation>, ConnectionError> {
        Ok(None)
    }

    fn wait_for_reply_or_raw_error(
        &self,
        sequence: SequenceNumber,
    ) -> Result<ReplyOrError<Self::Buf>, ConnectionError> {
        if self.fail_translate {
            let mut err = vec![0u8; 32];
            err[0] = 0; // Error response
            err[1] = 3; // BadWindow
            err[2..4].copy_from_slice(&(sequence as u16).to_ne_bytes());
            return Ok(ReplyOrError::Error(err));
        }
        // TranslateCoordinatesReply wire layout (32 bytes):
        // [0]: response_type=1, [1]: same_screen=1, [2..4]: sequence,
        // [4..8]: length=0, [8..12]: child=0, [12..14]: dst_x, [14..16]: dst_y
        let mut reply = vec![0u8; 32];
        reply[0] = 1;
        reply[1] = 1;
        reply[2..4].copy_from_slice(&(sequence as u16).to_ne_bytes());
        reply[12..14].copy_from_slice(&self.translate_dst.0.to_ne_bytes());
        reply[14..16].copy_from_slice(&self.translate_dst.1.to_ne_bytes());
        Ok(ReplyOrError::Reply(reply))
    }

    fn wait_for_reply(
        &self,
        _sequence: SequenceNumber,
    ) -> Result<Option<Self::Buf>, ConnectionError> {
        Ok(None)
    }

    fn wait_for_reply_with_fds_raw(
        &self,
        _sequence: SequenceNumber,
    ) -> Result<ReplyOrError<(Self::Buf, Vec<RawFdContainer>), Self::Buf>, ConnectionError> {
        Err(ConnectionError::UnsupportedExtension)
    }

    fn check_for_error(&self, sequence: SequenceNumber) -> Result<(), ReplyError> {
        self.checked_seqs.borrow_mut().push(sequence);
        if self.fail_send_check {
            return Err(Self::bad_window_error());
        }
        Ok(())
    }

    fn check_for_raw_error(
        &self,
        sequence: SequenceNumber,
    ) -> Result<Option<Self::Buf>, ConnectionError> {
        self.checked_seqs.borrow_mut().push(sequence);
        Ok(None)
    }

    fn maximum_request_bytes(&self) -> usize {
        65536
    }

    fn prefetch_maximum_request_bytes(&self) {}

    fn parse_error(&self, _error: &[u8]) -> Result<X11WireError, ParseError> {
        match Self::bad_window_error() {
            ReplyError::X11Error(err) => Ok(err),
            ReplyError::ConnectionError(_) => unreachable!(),
        }
    }

    fn parse_event(&self, _event: &[u8]) -> Result<Event, ParseError> {
        Err(ParseError::InvalidValue)
    }
}

impl Connection for MockX11Connection {
    fn wait_for_raw_event_with_sequence(
        &self,
    ) -> Result<(Self::Buf, SequenceNumber), ConnectionError> {
        Err(ConnectionError::UnsupportedExtension)
    }

    fn poll_for_raw_event_with_sequence(
        &self,
    ) -> Result<Option<(Self::Buf, SequenceNumber)>, ConnectionError> {
        Ok(None)
    }

    fn flush(&self) -> Result<(), ConnectionError> {
        *self.flushes.borrow_mut() += 1;
        Ok(())
    }

    fn setup(&self) -> &Setup {
        unimplemented!("not used by performance dispatch")
    }

    fn generate_id(&self) -> Result<u32, ReplyOrIdError> {
        Ok(1)
    }
}

fn parse_send_event_request(req: &RecordedRequest) -> (bool, X11Window, EventMask, [u8; 32]) {
    // SendEvent wire layout (44 bytes):
    // [0]: opcode=25, [1]: propagate, [2..4]: length=11,
    // [4..8]: destination, [8..12]: event_mask, [12..44]: event
    assert_eq!(req.opcode, 25, "expected SendEvent opcode 25");
    assert_eq!(req.bytes.len(), 44);
    let propagate = req.bytes[1] != 0;
    let destination = u32::from_ne_bytes(req.bytes[4..8].try_into().unwrap());
    let event_mask = EventMask::from(u32::from_ne_bytes(req.bytes[8..12].try_into().unwrap()));
    let event: [u8; 32] = req.bytes[12..44].try_into().unwrap();
    (propagate, destination, event_mask, event)
}

#[test]
fn classifies_xcb_xlib_wayland_and_unsupported_handles() {
    let xcb = XcbWindowHandle::new(NonZeroU32::new(0x0040_0007).unwrap());
    assert_eq!(
        classify_raw_handle(RawWindowHandle::Xcb(xcb)).unwrap(),
        0x0040_0007
    );

    let xlib = XlibWindowHandle::new(0x0080_0009);
    assert_eq!(
        classify_raw_handle(RawWindowHandle::Xlib(xlib)).unwrap(),
        0x0080_0009
    );

    let zero_xlib = XlibWindowHandle::new(0);
    assert!(matches!(
        classify_raw_handle(RawWindowHandle::Xlib(zero_xlib)),
        Err(Error::UnsupportedWindowHandle)
    ));

    #[cfg(target_pointer_width = "64")]
    {
        let overflow_xlib = XlibWindowHandle::new(u64::from(u32::MAX) + 1);
        assert!(matches!(
            classify_raw_handle(RawWindowHandle::Xlib(overflow_xlib)),
            Err(Error::UnsupportedWindowHandle)
        ));
    }

    let wayland = WaylandWindowHandle::new(NonNull::dangling());
    let wayland_err = classify_raw_handle(RawWindowHandle::Wayland(wayland)).unwrap_err();
    assert!(matches!(wayland_err, Error::WaylandUnsupported));
    let message = wayland_err.to_string();
    assert!(message.contains("X11/XWayland"), "message: {message}");
    assert!(
        message.contains("WAYLAND_DISPLAY=\"\""),
        "message: {message}"
    );

    let appkit = AppKitWindowHandle::new(NonNull::dangling());
    assert!(matches!(
        classify_raw_handle(RawWindowHandle::AppKit(appkit)),
        Err(Error::UnsupportedWindowHandle)
    ));
}

#[test]
fn converts_logical_coordinates_to_device_i16_and_rejects_invalid_values() {
    assert_eq!(logical_to_device_i16("x", 100.0, 1.0).unwrap(), 100);
    assert_eq!(logical_to_device_i16("x", 100.0, 1.25).unwrap(), 125);
    assert_eq!(logical_to_device_i16("x", 100.0, 1.5).unwrap(), 150);
    assert_eq!(logical_to_device_i16("y", 220.4, 2.0).unwrap(), 441);
    assert_eq!(logical_to_device_i16("y", -12.6, 1.0).unwrap(), -13);
    assert_eq!(
        logical_to_device_i16("y", f64::from(i16::MAX), 1.0).unwrap(),
        i16::MAX
    );
    assert_eq!(
        logical_to_device_i16("y", f64::from(i16::MIN), 1.0).unwrap(),
        i16::MIN
    );

    for (value, scale) in [
        (f64::NAN, 1.0),
        (f64::INFINITY, 1.0),
        (f64::NEG_INFINITY, 1.0),
        (100.0, 0.0),
        (100.0, -1.0),
        (100.0, f64::NAN),
        (100.0, f64::INFINITY),
        (40_000.0, 1.0),
        (-40_000.0, 1.0),
        (20_000.0, 2.0),
    ] {
        assert!(
            matches!(
                logical_to_device_i16("y", value, scale),
                Err(Error::InvalidCoordinate { axis: "y", .. })
            ),
            "expected InvalidCoordinate for value={value}, scale={scale}"
        );
    }
}

#[test]
fn maps_scroll_delta_to_x11_buttons_and_gpui_line_deltas() {
    assert_eq!(scroll_button(32), Some(SCROLL_BUTTON_UP));
    assert_eq!(scroll_button(1), Some(SCROLL_BUTTON_UP));
    assert_eq!(scroll_button(i32::MAX), Some(SCROLL_BUTTON_UP));

    assert_eq!(scroll_button(-32), Some(SCROLL_BUTTON_DOWN));
    assert_eq!(scroll_button(-1), Some(SCROLL_BUTTON_DOWN));
    assert_eq!(scroll_button(i32::MIN), Some(SCROLL_BUTTON_DOWN));

    assert_eq!(scroll_button(0), None);

    assert_eq!(scroll_lines_y(SCROLL_BUTTON_UP), SCROLL_LINES);
    assert_eq!(scroll_lines_y(SCROLL_BUTTON_DOWN), -SCROLL_LINES);
    assert_eq!(scroll_lines_y(1), 0.0);

    assert_eq!(release_state_mask(SCROLL_BUTTON_UP), KeyButMask::BUTTON4);
    assert_eq!(release_state_mask(SCROLL_BUTTON_DOWN), KeyButMask::BUTTON5);
    assert_eq!(release_state_mask(1), KeyButMask::default());
}

#[test]
fn builds_window_local_x11_motion_and_scroll_wire_events() {
    let window = 0x0040_0007;
    let root = 0x0000_0100;

    let motion = motion_notify_event(window, root, 150, 240, 350, 440);
    let motion_wire: [u8; 32] = motion.into();
    let (parsed_motion, rest) = MotionNotifyEvent::try_parse(&motion_wire).unwrap();
    assert!(rest.is_empty());
    assert_eq!(parsed_motion.response_type, MOTION_NOTIFY_EVENT);
    assert_eq!(parsed_motion.detail, Motion::NORMAL);
    assert_eq!(parsed_motion.root, root);
    assert_eq!(parsed_motion.event, window);
    assert_eq!(parsed_motion.child, NONE);
    assert_eq!((parsed_motion.event_x, parsed_motion.event_y), (150, 240));
    assert_eq!((parsed_motion.root_x, parsed_motion.root_y), (350, 440));
    assert_eq!(parsed_motion.state, KeyButMask::default());
    assert!(parsed_motion.same_screen);

    let press = button_press_event(window, root, SCROLL_BUTTON_DOWN, 150, 240, 350, 440);
    let press_wire: [u8; 32] = press.into();
    let (parsed_press, rest) = ButtonPressEvent::try_parse(&press_wire).unwrap();
    assert!(rest.is_empty());
    assert_eq!(parsed_press.response_type, BUTTON_PRESS_EVENT);
    assert_eq!(parsed_press.detail, SCROLL_BUTTON_DOWN);
    assert_eq!(parsed_press.event, window);
    assert_eq!(parsed_press.root, root);
    assert_eq!(parsed_press.state, KeyButMask::default());
    assert!(parsed_press.same_screen);

    let release = button_release_event(window, root, SCROLL_BUTTON_DOWN, 150, 240, 350, 440);
    let release_wire: [u8; 32] = release.into();
    let (parsed_release, rest) = ButtonReleaseEvent::try_parse(&release_wire).unwrap();
    assert!(rest.is_empty());
    assert_eq!(parsed_release.response_type, BUTTON_RELEASE_EVENT);
    assert_eq!(parsed_release.detail, SCROLL_BUTTON_DOWN);
    assert_eq!(parsed_release.event, window);
    assert_eq!(parsed_release.root, root);
    assert_eq!(parsed_release.state, KeyButMask::BUTTON5);
    assert!(parsed_release.same_screen);
}

#[test]
fn sends_hover_only_and_scroll_button_sequences_over_x11_connection() {
    let window = 0x0040_0007;
    let root = 0x0000_0100;

    // Hover only (no scroll)
    let hover_conn = MockX11Connection::new((400, 500));
    let button = send_x11_events_on_conn(&hover_conn, window, root, 100, 180, None).unwrap();
    assert_eq!(button, None);
    assert_eq!(*hover_conn.flushes.borrow(), 1);
    assert_eq!(hover_conn.checked_seqs.borrow().len(), 1);
    let reqs = hover_conn.requests.borrow();
    assert_eq!(reqs.len(), 2); // TranslateCoordinates + MotionNotify SendEvent
    assert_eq!(reqs[0].opcode, 40); // TranslateCoordinates
    let (propagate, dest, mask, raw_event) = parse_send_event_request(&reqs[1]);
    assert!(!propagate);
    assert_eq!(dest, window);
    assert_eq!(mask, EventMask::NO_EVENT);
    let (motion, _) = MotionNotifyEvent::try_parse(&raw_event).unwrap();
    assert_eq!(motion.response_type, MOTION_NOTIFY_EVENT);
    assert_eq!((motion.event_x, motion.event_y), (100, 180));
    assert_eq!((motion.root_x, motion.root_y), (400, 500));

    // Zero scroll delta behaves identically to hover only
    let zero_conn = MockX11Connection::new((400, 500));
    let button = send_x11_events_on_conn(&zero_conn, window, root, 100, 180, Some(0)).unwrap();
    assert_eq!(button, None);
    assert_eq!(zero_conn.requests.borrow().len(), 2);

    // Negative scroll delta sends MotionNotify + ButtonPress(5) + ButtonRelease(5)
    let down_conn = MockX11Connection::new((420, 540));
    let button = send_x11_events_on_conn(&down_conn, window, root, 100, 220, Some(-32)).unwrap();
    assert_eq!(button, Some(SCROLL_BUTTON_DOWN));
    assert_eq!(*down_conn.flushes.borrow(), 1);
    assert_eq!(down_conn.checked_seqs.borrow().len(), 3);
    let reqs = down_conn.requests.borrow();
    assert_eq!(reqs.len(), 4);
    let (p1, d1, m1, ev1) = parse_send_event_request(&reqs[1]);
    let (p2, d2, m2, ev2) = parse_send_event_request(&reqs[2]);
    let (p3, d3, m3, ev3) = parse_send_event_request(&reqs[3]);
    assert!(!p1 && !p2 && !p3);
    assert_eq!((d1, d2, d3), (window, window, window));
    assert_eq!(
        (m1, m2, m3),
        (
            EventMask::NO_EVENT,
            EventMask::NO_EVENT,
            EventMask::NO_EVENT
        )
    );
    assert_eq!(
        MotionNotifyEvent::try_parse(&ev1).unwrap().0.response_type,
        MOTION_NOTIFY_EVENT
    );
    let (press, _) = ButtonPressEvent::try_parse(&ev2).unwrap();
    assert_eq!(press.response_type, BUTTON_PRESS_EVENT);
    assert_eq!(press.detail, SCROLL_BUTTON_DOWN);
    let (release, _) = ButtonReleaseEvent::try_parse(&ev3).unwrap();
    assert_eq!(release.response_type, BUTTON_RELEASE_EVENT);
    assert_eq!(release.detail, SCROLL_BUTTON_DOWN);
    assert_eq!(release.state, KeyButMask::BUTTON5);

    // Positive scroll delta sends MotionNotify + ButtonPress(4) + ButtonRelease(4)
    let up_conn = MockX11Connection::new((420, 540));
    let button = send_x11_events_on_conn(&up_conn, window, root, 100, 220, Some(32)).unwrap();
    assert_eq!(button, Some(SCROLL_BUTTON_UP));
    let reqs = up_conn.requests.borrow();
    assert_eq!(reqs.len(), 4);
    let (_, _, _, ev2) = parse_send_event_request(&reqs[2]);
    let (_, _, _, ev3) = parse_send_event_request(&reqs[3]);
    assert_eq!(
        ButtonPressEvent::try_parse(&ev2).unwrap().0.detail,
        SCROLL_BUTTON_UP
    );
    let (release, _) = ButtonReleaseEvent::try_parse(&ev3).unwrap();
    assert_eq!(release.detail, SCROLL_BUTTON_UP);
    assert_eq!(release.state, KeyButMask::BUTTON4);
}

#[test]
fn propagates_x11_window_and_connect_errors() {
    let mut bad_translate = MockX11Connection::new((0, 0));
    bad_translate.fail_translate = true;
    let err =
        send_x11_events_on_conn(&bad_translate, 0x0040_0007, 0x100, 100, 100, None).unwrap_err();
    assert!(matches!(err, Error::Reply(_)));
    assert!(err.source().is_some());

    let mut bad_check = MockX11Connection::new((0, 0));
    bad_check.fail_send_check = true;
    let err =
        send_x11_events_on_conn(&bad_check, 0x0040_0007, 0x100, 100, 100, Some(-32)).unwrap_err();
    assert!(matches!(err, Error::Reply(_)));
    assert!(err.source().is_some());

    let connect_err =
        connect_on_display(Some("sheprd-nonexistent-display:999"), 1, 1.0).unwrap_err();
    assert!(matches!(connect_err, Error::Connect(_)));
    assert!(connect_err.source().is_some());
}

struct ScrollCaptureView {
    deltas: Rc<RefCell<Vec<Point<f32>>>>,
}

impl Render for ScrollCaptureView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let deltas = Rc::clone(&self.deltas);
        div().size_full().on_scroll(move |event, _window, _cx| {
            let ScrollDelta::Lines(lines) = event.delta else {
                panic!("expected line scroll delta, got {:?}", event.delta);
            };
            deltas.borrow_mut().push(lines);
        })
    }
}

#[gpui::test]
fn gpui_dispatch_updates_mouse_position_and_delivers_scroll_events(cx: &mut TestAppContext) {
    let deltas = Rc::new(RefCell::new(Vec::new()));
    let view_deltas = Rc::clone(&deltas);
    let window = cx.add_window(|_window, _cx| ScrollCaptureView {
        deltas: view_deltas,
    });

    AnyWindowHandle::from(window)
        .update(cx, |_root, window, cx| {
            window.draw(cx).clear(cx);
            dispatch_gpui_events(window, 140.0, None, cx);
            assert_eq!(window.mouse_position(), point(px(100.), px(140.)));
            assert!(deltas.borrow().is_empty());

            dispatch_gpui_events(window, 180.0, Some(SCROLL_BUTTON_DOWN), cx);
            assert_eq!(window.mouse_position(), point(px(100.), px(180.)));

            dispatch_gpui_events(window, 220.0, Some(SCROLL_BUTTON_UP), cx);
            assert_eq!(window.mouse_position(), point(px(100.), px(220.)));
        })
        .unwrap();

    assert_eq!(
        *deltas.borrow(),
        vec![point(0.0, -SCROLL_LINES), point(0.0, SCROLL_LINES)]
    );
}
