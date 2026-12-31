//! The screen as pictures GPUI draws, and its mouse and keyboard.

use gpui::{
    App, Bounds, Context, DevicePixels, Entity, FocusHandle, IntoElement, KeyBinding, KeyDownEvent,
    KeyUpEvent, Keystroke, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, NoAction, ObjectFit, Pixels, Point, Render, RenderImage,
    ScrollEvent, Task, Window, canvas, div, img, prelude::*, px, size,
};
use image::{Frame, RgbaImage};
use sheprd_machine_screen::rfb::{Input, keys};
use sheprd_vm_menubar::{
    capture::Pixels as Captured,
    overview::MachineView,
    viewer::{HumanLeases, screen::GuestScreen},
};
use std::{path::PathBuf, rc::Rc, sync::Arc};

/// The key context while the person drives the machine that has the keyboard.
const DRIVEN: &str = "DrivenGuest";
const BUTTONS: [(MouseButton, u8); 3] = [
    (MouseButton::Left, 1),
    (MouseButton::Middle, 2),
    (MouseButton::Right, 4),
];
const WHEEL_UP: u8 = 8;
const WHEEL_DOWN: u8 = 16;

/// Leaves the app's shortcuts to the guest the person drives.
pub(crate) fn bindings() -> impl Iterator<Item = KeyBinding> {
    super::super::SHORTCUTS
        .into_iter()
        .chain(["tab", "shift-tab"])
        .map(|keys| KeyBinding::new(keys, NoAction, Some(DRIVEN)))
}

pub(crate) struct LiveScreen {
    guest: Rc<GuestScreen>,
    view: Entity<GuestView>,
}

impl LiveScreen {
    pub(crate) fn open(
        machine: &MachineView,
        leases: HumanLeases,
        broker: PathBuf,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let (changed, changes) = async_channel::bounded(1);
        let guest = Rc::new(GuestScreen::open(
            &machine.name,
            leases,
            broker,
            move || {
                // A full channel already has the window look.
                let _ = changed.try_send(());
            },
        ));
        let shown = Rc::clone(&guest);
        let view = cx.new(|cx| GuestView::new(shown, changes, window, cx));
        Some(Self { guest, view })
    }

    pub(crate) fn element(&self) -> impl IntoElement {
        self.view.clone()
    }

    pub(crate) fn matches(&self, machine: &MachineView) -> bool {
        self.machine() == machine.name
    }

    pub(crate) fn machine(&self) -> &str {
        self.guest.machine()
    }

    /// See [`GuestScreen::keep_up`].
    pub(crate) fn keep_up(&self) {
        self.guest.keep_up();
    }

    pub(crate) fn status(&self) -> Option<&'static str> {
        self.guest.status()
    }

    pub(crate) fn guest_size(&self) -> Option<(u32, u32)> {
        self.guest.guest_size()
    }

    /// The screen as it is, to be read off the UI thread.
    pub(crate) fn snapshot(
        &self,
        cx: &App,
    ) -> Option<impl FnOnce() -> Option<Captured> + Send + use<>> {
        let picture = self.view.read(cx).picture.clone()?;
        Some(move || captured(&picture))
    }
}

/// `picture`, which is blue first, as a capture is saved.
fn captured(picture: &RenderImage) -> Option<Captured> {
    let size = picture.size(0);
    let bgra = picture.as_bytes(0)?;
    Some(Captured {
        width: size.width.0.try_into().ok()?,
        height: size.height.0.try_into().ok()?,
        rgb: bgra
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[blue, green, red, _]| [red, green, blue])
            .collect(),
    })
}

struct GuestView {
    guest: Rc<GuestScreen>,
    picture: Option<Arc<RenderImage>>,
    focus: FocusHandle,
    /// Where the picture was last drawn, within the room it had.
    bounds: Option<Bounds<Pixels>>,
    held: Held,
    _changes: Task<()>,
}

/// What the person physically holds. The RFB session tracks which modifiers
/// the broker allowed through.
#[derive(Default)]
struct Held {
    buttons: u8,
    modifiers: Modifiers,
    keys: Vec<(u32, Option<u32>)>,
    /// Where the pointer was last, in the guest's pixels.
    at: (u16, u16),
}

impl Held {
    /// Release keys and buttons at the last pointer position. The caller
    /// also asks the session to release its modifiers.
    fn release(&mut self) -> Vec<Input> {
        let keys = self.keys.drain(..).map(|(keysym, xt_scancode)| Input::Key {
            keysym,
            xt_scancode,
            down: false,
        });
        let mut let_go: Vec<Input> = keys.collect();
        self.modifiers = Modifiers::none();
        if std::mem::take(&mut self.buttons) != 0 {
            let (x, y) = self.at;
            let_go.push(Input::Pointer {
                x,
                y,
                button_mask: 0,
            });
        }
        let_go
    }

    fn is_empty(&self) -> bool {
        self.buttons == 0 && self.keys.is_empty() && !self.modifiers.modified()
    }
}

impl GuestView {
    fn new(
        guest: Rc<GuestScreen>,
        changes: async_channel::Receiver<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |view, _, _| view.release())
            .detach();
        cx.observe_window_activation(window, |view, window, _| {
            if !window.is_window_active() {
                view.release();
            }
        })
        .detach();
        // The window keeps every picture it drew until told.
        cx.on_release_in(window, |view, window, cx| {
            if let Some(picture) = view.picture.take() {
                cx.drop_image(picture, Some(window));
            }
        })
        .detach();
        let changes = cx.spawn_in(window, async move |view, cx| {
            while changes.recv().await.is_ok() {
                if view
                    .update_in(cx, |view, window, cx| view.take_frame(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            guest,
            picture: None,
            focus,
            bounds: None,
            held: Held::default(),
            _changes: changes,
        }
    }

    fn take_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frame) = self.guest.take_frame() else {
            return;
        };
        let pixels = RgbaImage::from_raw(frame.width.into(), frame.height.into(), frame.bgra);
        let Some(pixels) = pixels else {
            return;
        };
        // Already in the order GPUI draws, blue first.
        let picture = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
        if let Some(old) = self.picture.replace(picture) {
            cx.drop_image(old, Some(window));
        }
        cx.notify();
    }

    /// Where in the guest `at` is, at the nearest edge if it is outside.
    fn point(&self, at: Point<Pixels>) -> Option<(u16, u16)> {
        within(self.bounds?, at, self.guest.guest_size()?)
    }

    fn release(&mut self) {
        for input in self.held.release() {
            self.guest.let_go(input);
        }
        self.guest.release_modifiers([false; 4]);
    }

    fn keyboard(&mut self, now: Modifiers, key: Option<Input>) {
        let was = std::mem::replace(&mut self.held.modifiers, now);
        if was.modified() && was != now {
            self.guest.release_modifiers(flags(&now));
        }
        if key.is_some() || now.modified() {
            self.guest.keyboard(flags(&now), key);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.guest.driving() {
            return;
        }
        let now = down_with(&event.keystroke, window.modifiers());
        let press = key(&event.keystroke).map(|key| {
            cx.stop_propagation();
            if !self.held.keys.contains(&key) {
                self.held.keys.push(key);
            }
            Input::Key {
                keysym: key.0,
                xt_scancode: key.1,
                down: true,
            }
        });
        self.keyboard(now, press);
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((keysym, scancode)) = key(&event.keystroke) else {
            return;
        };
        cx.stop_propagation();
        // Shift let go first makes it another letter, but not another key.
        let same = |held: &(u32, Option<u32>)| {
            held.0 == keysym || (scancode.is_some() && held.1 == scancode)
        };
        for (keysym, xt_scancode) in self.held.keys.extract_if(.., |held| same(held)) {
            self.guest.let_go(Input::Key {
                keysym,
                xt_scancode,
                down: false,
            });
        }
    }

    fn button_down(
        &mut self,
        bit: u8,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.guest.touched();
        // Not on the bars beside a picture of another shape.
        if !self
            .bounds
            .is_some_and(|area| area.contains(&event.position))
        {
            return;
        }
        let Some((x, y)) = self.point(event.position) else {
            return;
        };
        if self.guest.driving() {
            self.held.at = (x, y);
            self.held.buttons |= bit;
            self.guest.press(Input::Pointer {
                x,
                y,
                button_mask: self.held.buttons,
            });
        }
    }

    fn button_up(&mut self, bit: u8, event: &MouseUpEvent) {
        if self.held.buttons & bit == 0 {
            return;
        }
        self.held.buttons &= !bit;
        if let Some((x, y)) = self.point(event.position) {
            self.held.at = (x, y);
            self.guest.let_go(Input::Pointer {
                x,
                y,
                button_mask: self.held.buttons,
            });
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent) {
        if let Some((x, y)) = self.point(event.position) {
            self.held.at = (x, y);
            self.guest.press(Input::Pointer {
                x,
                y,
                button_mask: self.held.buttons,
            });
        }
    }

    fn scrolled(&self, event: &ScrollEvent, cx: &mut Context<Self>) {
        // The page scrolls over a screen that is only looked at.
        if !self.guest.driving() {
            return;
        }
        cx.stop_propagation();
        let turned = f32::from(event.delta.pixel_delta(px(16.)).y);
        let Some((x, y)) = self.point(event.position).filter(|_| turned != 0.) else {
            return;
        };
        let wheel = if turned > 0. { WHEEL_UP } else { WHEEL_DOWN };
        for button_mask in [self.held.buttons | wheel, self.held.buttons] {
            self.guest.press(Input::Pointer { x, y, button_mask });
        }
    }
}

impl Render for GuestView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.guest.mark_drawn();
        let driving = self.guest.driving();
        if !driving && !self.held.is_empty() {
            self.release();
        }
        let view = cx.entity().downgrade();
        let mut screen = div()
            .id("guest-screen")
            .track_focus(&self.focus)
            .when(driving, |screen| screen.key_context(DRIVEN))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(gpui::black())
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(
                cx.listener(|view, event: &ModifiersChangedEvent, window, _| {
                    if view.guest.driving() && view.focus.is_focused(window) {
                        view.keyboard(event.modifiers, None);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|view, event, _, _| view.moved(event)))
            .on_scroll(cx.listener(|view, event, _, cx| view.scrolled(event, cx)));
        for (button, bit) in BUTTONS {
            screen = screen
                .on_mouse_down(
                    button,
                    cx.listener(move |view, event, window, cx| {
                        view.button_down(bit, event, window, cx);
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |view, event, _, _| view.button_up(bit, event)),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(move |view, event, _, _| view.button_up(bit, event)),
                );
        }
        screen
            .children(self.picture.clone().map(|picture| {
                img(picture)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = view.update(cx, |view, _| {
                            let guest = view.guest.guest_size();
                            view.bounds = guest.map(|size| fitted(bounds, size));
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }
}

fn key(keystroke: &Keystroke) -> Option<(u32, Option<u32>)> {
    keys::map(&keystroke.key, keystroke.key_char.as_deref())
}

/// The modifiers down with a key. GPUI says that Shift is up for a key it took
/// part in, as in `|`, but the guest makes that out of the two again.
fn down_with(key: &Keystroke, window: Modifiers) -> Modifiers {
    Modifiers {
        shift: key.modifiers.shift || window.shift,
        ..key.modifiers
    }
}

fn flags(of: &Modifiers) -> [bool; 4] {
    [of.control, of.shift, of.alt, of.platform]
}

/// Where a screen of `guest` size shows in `room`, as large as it can be
/// without changing its shape.
fn fitted(room: Bounds<Pixels>, guest: (u32, u32)) -> Bounds<Pixels> {
    let pixels = |length: u32| DevicePixels(i32::try_from(length).unwrap_or(i32::MAX));
    ObjectFit::Contain.get_bounds(room, size(pixels(guest.0), pixels(guest.1)))
}

/// The guest's pixel under `at`, for a screen of `size` that fills `bounds`.
fn within(bounds: Bounds<Pixels>, at: Point<Pixels>, size: (u32, u32)) -> Option<(u16, u16)> {
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return None;
    }
    let pixel = |share: f32, length: u32| {
        let last = length.saturating_sub(1) as f32;
        (share.clamp(0., 1.) * last).round() as u16
    };
    let from = at - bounds.origin;
    Some((
        pixel(from.x / bounds.size.width, size.0),
        pixel(from.y / bounds.size.height, size.1),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn the_pointer_lands_where_the_picture_shows() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(640.), px(400.)));
        let at = |x, y| within(bounds, point(px(x), px(y)), (1280, 800));
        assert_eq!(at(100., 50.), Some((0, 0)));
        assert_eq!(at(740., 450.), Some((1279, 799)));
        assert_eq!(at(420., 250.), Some((640, 400)));
        // A drag that leaves the picture ends at its edge.
        assert_eq!(at(0., 900.), Some((0, 799)));
        assert_eq!(
            within(Bounds::default(), point(px(0.), px(0.)), (1, 1)),
            None
        );
    }

    #[test]
    fn a_larger_room_keeps_the_shape_of_the_screen() {
        let room = Bounds::new(point(px(10.), px(20.)), size(px(1000.), px(400.)));
        let shown = fitted(room, (1280, 800));
        assert_eq!(shown.size, size(px(640.), px(400.)));
        assert_eq!(shown.origin, point(px(190.), px(20.)));
        assert!(!shown.contains(&point(px(100.), px(100.))));
        assert_eq!(
            within(shown, point(px(510.), px(220.)), (1280, 800)),
            Some((640, 400))
        );
    }

    #[test]
    fn a_capture_has_the_colors_of_the_screen() {
        let pixels = RgbaImage::from_raw(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
        let read = captured(&RenderImage::new(vec![Frame::new(pixels)])).unwrap();
        assert_eq!((read.width, read.height), (2, 1));
        assert_eq!(read.rgb, [3, 2, 1, 6, 5, 4]);
    }

    #[test]
    fn a_shifted_symbol_keeps_shift_down() {
        let mut bar = Keystroke::parse("|").unwrap();
        bar.modifiers = Modifiers::none();
        assert!(down_with(&bar, Modifiers::shift()).shift);
        assert!(!down_with(&bar, Modifiers::none()).shift);
        let copy = Keystroke::parse("ctrl-c").unwrap();
        assert_eq!(down_with(&copy, Modifiers::none()), Modifiers::control());
    }

    #[test]
    fn letting_go_releases_every_key_and_button_once() {
        let mut held = Held {
            buttons: 1,
            modifiers: Modifiers::control(),
            keys: vec![(0x61, Some(0x1E))],
            at: (3, 4),
        };
        let let_go = held.release();
        assert_eq!(
            let_go,
            [
                Input::Key {
                    keysym: 0x61,
                    xt_scancode: Some(0x1E),
                    down: false
                },
                Input::Pointer {
                    x: 3,
                    y: 4,
                    button_mask: 0
                },
            ]
        );
        assert!(held.is_empty() && held.release().is_empty());
    }
}
