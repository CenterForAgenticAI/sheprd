//! Interactive GPUI display surface for a local Linux KVM VM backed by RFB.
//!
//! Renders the latest BGRA `RenderImage` from [`crate::machine::backend::kvm::RfbSession`]
//! with `ObjectFit::Contain` letterbox mapping for pointer coordinates, scroll
//! wheel events, and `QEMU Extended Key Event` keyboard scancodes.

use super::{Store, Tab, TabId};
use crate::{
    SheprdWindow,
    i18n::fl,
    machine::{
        Name,
        backend::kvm::{RfbInput, RfbSession},
        picture::{self, LivePicture},
        readiness::{self, Readiness},
    },
};
use gpui::{prelude::*, *};
use sheprd_machine_screen::rfb::keys;
use std::collections::HashMap;

struct TabDisplay {
    recorder: crate::display::recording::Recorder,
    focus: FocusHandle,
    bounds: Option<Bounds<Pixels>>,
    buttons: u8,
    capture_keys: bool,
    modifiers: Modifiers,
    pressed_keys: Vec<(u32, Option<u32>)>,
    /// The guest's screen, which frees the textures of frames gone by.
    picture: LivePicture,
}

#[derive(Default)]
struct LocalMachineDisplays {
    tabs: HashMap<TabId, TabDisplay>,
}

impl Global for LocalMachineDisplays {}

pub(super) fn recorder(id: TabId, cx: &App) -> Option<crate::display::recording::Recorder> {
    cx.try_global::<LocalMachineDisplays>()?
        .tabs
        .get(&id)
        .map(|tab| tab.recorder.clone())
}

impl SheprdWindow {
    /// Renders a running Linux KVM VM's live framebuffer with interactive mouse
    /// and keyboard forwarding.
    pub(super) fn render_kvm_display(
        &self,
        tab: &Tab,
        name: &Name,
        session: RfbSession,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let focus_new = cx.focus_handle();
        session.mark_drawn();
        let frame = session.frame();
        let (focus, capture_keys, retired, recorder) = {
            let displays = cx.default_global::<LocalMachineDisplays>();
            let entry = displays.tabs.entry(id).or_insert_with(|| TabDisplay {
                recorder: Default::default(),
                focus: focus_new,
                bounds: None,
                buttons: 0,
                capture_keys: false,
                modifiers: Modifiers::none(),
                pressed_keys: Vec::new(),
                picture: LivePicture::default(),
            });
            let retired = frame
                .as_ref()
                .and_then(|frame| entry.picture.show(frame.image.clone()));
            (
                entry.focus.clone(),
                entry.capture_keys,
                retired,
                entry.recorder.clone(),
            )
        };
        picture::release(retired, cx);

        let resolution = frame
            .as_ref()
            .map(|f| (f.width, f.height))
            .unwrap_or((1280, 800));
        let theme = &self.theme;

        let has_frame = frame.is_some();
        recorder.bind(has_frame.then_some(&session.feed));
        let picture = div().size_full().relative();
        let picture = if has_frame {
            picture.debug_selector(|| "kvm-display-frame".into())
        } else {
            picture
                .debug_selector(|| "kvm-display-connecting".into())
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(theme.muted))
                .child(fl!("machine-display-connecting", name = name.as_str()))
        };

        // The provisioned Wayland desktop paints a software cursor into
        // the framebuffer. Keep the host pointer during boot and on other
        // guests, where the frame may have no cursor at all.
        let guest_cursor = readiness::state(name) == Readiness::Ready;
        let s_move = session.clone();
        let s_scroll = session.clone();
        let s_mods = session.clone();
        let s_keydown = session.clone();
        let s_keyup = session.clone();
        let s_blur = session.clone();
        let name_keydown = name.clone();
        let name_scroll = name.clone();

        let badge_label = if capture_keys {
            fl!(
                "machine-display-keys-captured",
                width = resolution.0,
                height = resolution.1
            )
        } else {
            fl!(
                "machine-display-capture-keys",
                width = resolution.0,
                height = resolution.1
            )
        };

        let mut display = div()
            .id(("kvm-display", u64::from(id)))
            .debug_selector(|| "kvm-display".into())
            .size_full()
            .relative()
            .bg(rgb(0x000000))
            .track_focus(&focus)
            .on_modifiers_changed(cx.listener(
                move |_, event: &ModifiersChangedEvent, window, cx| {
                    let displays = cx.default_global::<LocalMachineDisplays>();
                    let Some(entry) = displays.tabs.get_mut(&id) else {
                        return;
                    };
                    if !entry.focus.is_focused(window) {
                        return;
                    }
                    sync_modifiers(&mut entry.modifiers, event.modifiers, &mut |input| {
                        s_mods.send_input(input);
                    });
                },
            ))
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
                let mapped = {
                    let displays = cx.default_global::<LocalMachineDisplays>();
                    let Some(entry) = displays.tabs.get_mut(&id) else {
                        return;
                    };
                    if !entry.capture_keys && is_host_app_shortcut(&event.keystroke) {
                        release_all_keys(entry, &mut |input| s_keydown.send_input(input));
                        return;
                    }
                    sync_modifiers(
                        &mut entry.modifiers,
                        down_with(&event.keystroke, window.modifiers()),
                        &mut |input| s_keydown.send_input(input),
                    );
                    let mapped = map_keystroke(&event.keystroke);
                    if let Some((keysym, scancode)) = mapped
                        && !entry.pressed_keys.contains(&(keysym, scancode))
                    {
                        entry.pressed_keys.push((keysym, scancode));
                    }
                    mapped
                };
                if let Some((keysym, scancode)) = mapped {
                    crate::machine::broker::notify_human_interaction(&name_keydown);
                    cx.stop_propagation();
                    s_keydown.send_input(RfbInput::Key {
                        keysym,
                        xt_scancode: scancode,
                        down: true,
                    });
                }
            }))
            .on_key_up(cx.listener(move |_, event: &KeyUpEvent, _, cx| {
                if let Some((keysym, scancode)) = map_keystroke(&event.keystroke) {
                    cx.stop_propagation();
                    if let Some(entry) = cx
                        .default_global::<LocalMachineDisplays>()
                        .tabs
                        .get_mut(&id)
                    {
                        entry.pressed_keys.retain(|&(ks, sc)| {
                            ks != keysym && (scancode.is_none() || sc != scancode)
                        });
                    }
                    s_keyup.send_input(RfbInput::Key {
                        keysym,
                        xt_scancode: scancode,
                        down: false,
                    });
                }
            }))
            .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
                let Some((x, y, mask)) = pointer_coords(id, event.position, resolution, cx) else {
                    return;
                };
                if guest_cursor {
                    crate::composition::hide_cursor_until_mouse_moves();
                }
                s_move.send_input(RfbInput::Pointer {
                    x,
                    y,
                    button_mask: mask,
                });
            }))
            .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
                let Some((x, y, mask)) = pointer_coords(id, event.position, resolution, cx) else {
                    return;
                };
                let delta = event.delta.pixel_delta(px(16.));
                let wheel_bit = if f32::from(delta.y) > 0.0 {
                    8u8 // wheel up
                } else if f32::from(delta.y) < 0.0 {
                    16u8 // wheel down
                } else {
                    return;
                };
                crate::machine::broker::notify_human_interaction(&name_scroll);
                s_scroll.send_input(RfbInput::Pointer {
                    x,
                    y,
                    button_mask: mask | wheel_bit,
                });
                s_scroll.send_input(RfbInput::Pointer {
                    x,
                    y,
                    button_mask: mask,
                });
            }))
            // A nested img can grow taller than a wide, short tab. Paint
            // and hit-test the very same fitted rectangle instead.
            .child(
                picture.child(
                    canvas(
                        move |bounds, window, cx| {
                            let fitted = if has_frame {
                                frame_bounds(bounds, resolution)
                            } else {
                                None
                            };
                            if let Some(entry) = cx
                                .default_global::<LocalMachineDisplays>()
                                .tabs
                                .get_mut(&id)
                            {
                                entry.bounds = fitted;
                                if !entry.focus.is_focused(window)
                                    && (!entry.pressed_keys.is_empty()
                                        || entry.modifiers.modified())
                                {
                                    release_all_keys(entry, &mut |input| s_blur.send_input(input));
                                }
                            }
                            fitted
                        },
                        move |bounds, fitted, window, _| {
                            if let (Some(frame), Some(fitted)) = (frame, fitted)
                                && let Err(error) = window.paint_image(
                                    bounds,
                                    fitted,
                                    Corners::default(),
                                    frame.image,
                                    0,
                                    false,
                                )
                            {
                                tracing::debug!(%error, "Could not paint the VM display");
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
            )
            .child(recorder.tab_controls(format!("kvm-{}", u64::from(id)), self, cx))
            .child(
                div()
                    .id(("kvm-capture-toggle", u64::from(id)))
                    .occlude()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .bg(rgb(theme.background))
                    .border_1()
                    .border_color(rgb(if capture_keys {
                        theme.primary()
                    } else {
                        theme.active
                    }))
                    .text_xs()
                    .text_color(rgb(theme.foreground))
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Some(entry) = cx
                            .default_global::<LocalMachineDisplays>()
                            .tabs
                            .get_mut(&id)
                        {
                            entry.capture_keys = !entry.capture_keys;
                        }
                        cx.notify();
                    }))
                    .child(badge_label),
            );
        for (button, bit) in [
            (MouseButton::Left, 1),
            (MouseButton::Middle, 2),
            (MouseButton::Right, 4),
        ] {
            let focus = focus.clone();
            let down = session.clone();
            let up = session.clone();
            let release = move |_: &mut Self,
                                event: &MouseUpEvent,
                                _: &mut Window,
                                cx: &mut Context<Self>| {
                send_button(id, event.position, resolution, bit, false, &up, cx);
            };
            display = display
                .on_mouse_down(
                    button,
                    cx.listener(move |_, event: &MouseDownEvent, window, cx| {
                        window.focus(&focus, cx);
                        send_button(id, event.position, resolution, bit, true, &down, cx);
                    }),
                )
                .on_mouse_up(button, cx.listener(release.clone()))
                .on_mouse_up_out(button, cx.listener(release));
        }
        if crate::machine::custom_unbootable_hint(name) {
            let source = cx.entity().downgrade();
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(("kvm-custom-iso-hint", u64::from(id)))
                        .debug_selector(|| "kvm-custom-iso-hint".into())
                        .w_full()
                        .px_3()
                        .py(px(6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .bg(rgb(theme.surface))
                        .border_b_1()
                        .border_color(rgb(theme.active))
                        .text_xs()
                        .text_color(rgb(theme.foreground))
                        .child(fl!("machine-display-custom-no-iso"))
                        .child(
                            div()
                                .id(("kvm-custom-open-settings", u64::from(id)))
                                .debug_selector(|| "kvm-custom-open-settings".into())
                                .flex_none()
                                .px_2()
                                .py(px(2.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(theme.active))
                                .cursor_pointer()
                                .hover(|style| style.bg(rgb(theme.active)))
                                .on_click(move |_, _, cx| {
                                    crate::settings_window::open_machines(source.clone(), None, cx);
                                })
                                .child(fl!("machine-display-open-settings")),
                        ),
                )
                .child(div().flex_1().min_h_0().w_full().child(display))
                .into_any_element();
        }
        display.into_any_element()
    }
}

/// Drops what the tabs the app no longer has kept, and frees their pictures.
pub(super) fn forget_closed(cx: &mut App) {
    let Some(displays) = cx.try_global::<LocalMachineDisplays>() else {
        return;
    };
    let store = cx.try_global::<Store>();
    let closed: Vec<TabId> = displays
        .tabs
        .keys()
        .filter(|id| store.is_some_and(|store| store.get(**id).is_none()))
        .copied()
        .collect();
    for id in closed {
        let gone = cx.global_mut::<LocalMachineDisplays>().tabs.remove(&id);
        if let Some(display) = gone {
            picture::release(display.picture.into_textures(), cx);
        }
    }
}

fn send_button(
    id: TabId,
    pos: Point<Pixels>,
    resolution: (u16, u16),
    bit: u8,
    pressed: bool,
    session: &RfbSession,
    cx: &mut Context<SheprdWindow>,
) {
    let displays = cx.default_global::<LocalMachineDisplays>();
    let Some(entry) = displays.tabs.get_mut(&id) else {
        return;
    };
    // Ignore presses in the black bars, but always finish an existing drag
    // at the nearest edge, even if the release is outside the display.
    if !pressed && entry.buttons & bit == 0 {
        return;
    }
    let point = entry
        .bounds
        .and_then(|bounds| frame_point(bounds, pos, resolution, !pressed));
    if pressed && point.is_some() {
        entry.buttons |= bit;
    } else {
        entry.buttons &= !bit;
    }
    if let Some((x, y)) = point {
        session.send_input(RfbInput::Pointer {
            x,
            y,
            button_mask: entry.buttons,
        });
    }
}

fn pointer_coords(
    id: TabId,
    pos: Point<Pixels>,
    resolution: (u16, u16),
    cx: &mut Context<SheprdWindow>,
) -> Option<(u16, u16, u8)> {
    let displays = cx.default_global::<LocalMachineDisplays>();
    let entry = displays.tabs.get(&id)?;
    let (x, y) = frame_point(entry.bounds?, pos, resolution, entry.buttons != 0)?;
    Some((x, y, entry.buttons))
}

/// Use the same letterboxing as GPUI's image painter, in window coordinates.
fn frame_bounds(bounds: Bounds<Pixels>, (width, height): (u16, u16)) -> Option<Bounds<Pixels>> {
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) || width == 0 || height == 0 {
        return None;
    }
    let image = size(
        DevicePixels(i32::from(width)),
        DevicePixels(i32::from(height)),
    );
    Some(ObjectFit::Contain.get_bounds(bounds, image))
}

fn frame_point(
    bounds: Bounds<Pixels>,
    pos: Point<Pixels>,
    (width, height): (u16, u16),
    dragging: bool,
) -> Option<(u16, u16)> {
    if !dragging && !bounds.contains(&pos) {
        return None;
    }
    let offset = pos - bounds.origin;
    let pixel = |fraction: f32, length: u16| {
        (fraction.clamp(0., 1.) * f32::from(length - 1)).round() as u16
    };
    Some((
        pixel(offset.x / bounds.size.width, width),
        pixel(offset.y / bounds.size.height, height),
    ))
}

fn is_host_app_shortcut(key: &Keystroke) -> bool {
    // Keep Sheprd's Ctrl+Shift+* tab/window shortcuts on the host unless
    // the user toggles "Capture keys".
    key.modifiers.control && key.modifiers.shift
}

/// The modifiers down with a key. GPUI says that Shift is up for a key it took
/// part in, as in `|`, but the guest makes that out of the two again.
fn down_with(key: &Keystroke, window: Modifiers) -> Modifiers {
    Modifiers {
        shift: key.modifiers.shift || window.shift,
        ..key.modifiers
    }
}

/// Diffs modifier state and emits RFB key press/release events for Control,
/// Shift, Alt, and Super/Platform so guest shortcuts and uppercase letters work.
fn sync_modifiers(current: &mut Modifiers, target: Modifiers, emit: &mut impl FnMut(RfbInput)) {
    let held = |of: &Modifiers| [of.control, of.shift, of.alt, of.platform];
    keys::modifiers(held(current), held(&target)).for_each(emit);
    *current = target;
}

/// Releases all held keys and modifiers on the guest when focus leaves the VM.
fn release_all_keys(entry: &mut TabDisplay, emit: &mut impl FnMut(RfbInput)) {
    for (keysym, scancode) in entry.pressed_keys.drain(..) {
        emit(RfbInput::Key {
            keysym,
            xt_scancode: scancode,
            down: false,
        });
    }
    sync_modifiers(&mut entry.modifiers, Modifiers::none(), emit);
}

/// Maps a GPUI keystroke to an X11 keysym and optional XT Set-1 scancode for
/// QEMU's Extended Key Event encoding.
pub(crate) fn map_keystroke(key: &Keystroke) -> Option<(u32, Option<u32>)> {
    keys::map(&key.key, key.key_char.as_deref())
}

#[cfg(test)]
mod tests;
