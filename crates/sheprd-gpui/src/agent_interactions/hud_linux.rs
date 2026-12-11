//! Linux floating HUD platform integration (X11 / XWayland EWMH & Wayland no-op).
//!
//! - **X11 / XWayland** (`RawWindowHandle::Xcb` or `RawWindowHandle::Xlib`):
//!   applies Extended Window Manager Hints (EWMH) via a pure-Rust `x11rb`
//!   connection so the HUD floats above normal windows (`_NET_WM_STATE_ABOVE`),
//!   stays out of taskbars and pagers (`_NET_WM_STATE_SKIP_TASKBAR`,
//!   `_NET_WM_STATE_SKIP_PAGER`), and honors [`HudSpaces::All`] vs
//!   [`HudSpaces::Current`] via `_NET_WM_STATE_STICKY` and `_NET_WM_DESKTOP`.
//! - **Wayland** (`RawWindowHandle::Wayland`): intentionally a no-op. Standard
//!   `xdg_toplevel` surfaces cannot unilaterally request global always-on-top
//!   stacking or all-workspace pinning—the Wayland compositor retains exclusive
//!   policy control over stacking order and workspace membership.

use gpui::Window;
use sheprd_control_protocol::protocol::modal::HudSpaces;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    cookie::Cookie,
    errors::{ConnectError, ConnectionError, ReplyError},
    protocol::xproto::{
        Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, GetPropertyReply,
        InternAtomReply, MapState, PropMode, Window as X11Window,
    },
    wrapper::ConnectionExt as _,
};

/// EWMH source indication: normal application client (`1`).
pub(super) const EWMH_SOURCE_APPLICATION: u32 = 1;
/// EWMH `_NET_WM_DESKTOP` value requesting the window appear on all desktops.
pub(super) const EWMH_ALL_DESKTOPS: u32 = 0xFFFF_FFFF;
/// Maximum number of 32-bit `_NET_WM_STATE` atoms read from an existing window.
const MAX_STATE_ATOMS: u32 = 64;

/// Root-window event mask required by EWMH for `_NET_WM_STATE` and
/// `_NET_WM_DESKTOP` `ClientMessage` requests.
pub(super) fn ewmh_root_event_mask() -> EventMask {
    EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY
}

/// Typed X11 failures caught and degraded gracefully at the platform boundary.
#[derive(Debug, thiserror::Error)]
pub(super) enum X11Error {
    #[error("cannot connect to X11 display")]
    Connect(#[from] ConnectError),
    #[error("X11 connection error")]
    Connection(#[from] ConnectionError),
    #[error("X11 reply error")]
    Reply(#[from] ReplyError),
}

/// Classification of a Linux GPUI window handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinuxWindowTarget {
    /// X11 / XWayland window identified by its non-zero 32-bit XID.
    X11(X11Window),
    /// Native Wayland `wl_surface` (`xdg_toplevel` forbids unilateral
    /// always-on-top and all-workspaces hints).
    Wayland,
    /// Unrecognized, non-Linux, or invalid window handle.
    Unsupported,
}

/// EWMH `_NET_WM_STATE` action field (`data.l[0]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum WmStateAction {
    /// `_NET_WM_STATE_REMOVE` (`0`).
    Remove = 0,
    /// `_NET_WM_STATE_ADD` (`1`).
    Add = 1,
    /// `_NET_WM_STATE_TOGGLE` (`2`).
    #[allow(dead_code)]
    Toggle = 2,
}

impl WmStateAction {
    pub(super) const fn as_u32(self) -> u32 {
        self as u32
    }
}

/// Interned EWMH atoms used for the floating HUD window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EwmhAtoms {
    pub(super) net_wm_state: Atom,
    pub(super) net_wm_state_above: Atom,
    pub(super) net_wm_state_skip_taskbar: Atom,
    pub(super) net_wm_state_skip_pager: Atom,
    pub(super) net_wm_state_sticky: Atom,
    pub(super) net_wm_desktop: Atom,
    pub(super) net_current_desktop: Atom,
}

struct EwmhAtomCookies<'a, C: Connection> {
    net_wm_state: Cookie<'a, C, InternAtomReply>,
    net_wm_state_above: Cookie<'a, C, InternAtomReply>,
    net_wm_state_skip_taskbar: Cookie<'a, C, InternAtomReply>,
    net_wm_state_skip_pager: Cookie<'a, C, InternAtomReply>,
    net_wm_state_sticky: Cookie<'a, C, InternAtomReply>,
    net_wm_desktop: Cookie<'a, C, InternAtomReply>,
    net_current_desktop: Cookie<'a, C, InternAtomReply>,
}

impl EwmhAtoms {
    fn intern_cookies<C: Connection>(conn: &C) -> Result<EwmhAtomCookies<'_, C>, ConnectionError> {
        Ok(EwmhAtomCookies {
            net_wm_state: conn.intern_atom(false, b"_NET_WM_STATE")?,
            net_wm_state_above: conn.intern_atom(false, b"_NET_WM_STATE_ABOVE")?,
            net_wm_state_skip_taskbar: conn.intern_atom(false, b"_NET_WM_STATE_SKIP_TASKBAR")?,
            net_wm_state_skip_pager: conn.intern_atom(false, b"_NET_WM_STATE_SKIP_PAGER")?,
            net_wm_state_sticky: conn.intern_atom(false, b"_NET_WM_STATE_STICKY")?,
            net_wm_desktop: conn.intern_atom(false, b"_NET_WM_DESKTOP")?,
            net_current_desktop: conn.intern_atom(false, b"_NET_CURRENT_DESKTOP")?,
        })
    }

    pub(super) const fn floating_hud_states(&self) -> [Atom; 3] {
        [
            self.net_wm_state_above,
            self.net_wm_state_skip_taskbar,
            self.net_wm_state_skip_pager,
        ]
    }
}

impl<C: Connection> EwmhAtomCookies<'_, C> {
    fn reply(self) -> Result<EwmhAtoms, ReplyError> {
        Ok(EwmhAtoms {
            net_wm_state: self.net_wm_state.reply()?.atom,
            net_wm_state_above: self.net_wm_state_above.reply()?.atom,
            net_wm_state_skip_taskbar: self.net_wm_state_skip_taskbar.reply()?.atom,
            net_wm_state_skip_pager: self.net_wm_state_skip_pager.reply()?.atom,
            net_wm_state_sticky: self.net_wm_state_sticky.reply()?.atom,
            net_wm_desktop: self.net_wm_desktop.reply()?.atom,
            net_current_desktop: self.net_current_desktop.reply()?.atom,
        })
    }
}

/// Desired EWMH workspace updates for a [`HudSpaces`] value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpacesPlan {
    pub(super) sticky_action: WmStateAction,
    pub(super) desktop: Option<u32>,
}

/// Classifies a raw window handle into X11, Wayland, or unsupported.
pub(super) fn classify_raw_handle(raw: RawWindowHandle) -> LinuxWindowTarget {
    match raw {
        RawWindowHandle::Xcb(handle) => LinuxWindowTarget::X11(handle.window.get()),
        RawWindowHandle::Xlib(handle) => match u32::try_from(handle.window) {
            Ok(id) if id != 0 => LinuxWindowTarget::X11(id),
            _ => LinuxWindowTarget::Unsupported,
        },
        RawWindowHandle::Wayland(_) => LinuxWindowTarget::Wayland,
        _ => LinuxWindowTarget::Unsupported,
    }
}

fn window_target(window: &Window) -> LinuxWindowTarget {
    match HasWindowHandle::window_handle(window) {
        Ok(handle) => classify_raw_handle(handle.as_raw()),
        Err(_) => LinuxWindowTarget::Unsupported,
    }
}

/// Encodes one or more EWMH `_NET_WM_STATE` `ClientMessage` events (up to two
/// state atoms per message per EWMH §5.7). Zero atoms are ignored.
pub(super) fn wm_state_client_messages(
    window: X11Window,
    net_wm_state: Atom,
    action: WmStateAction,
    state_atoms: &[Atom],
) -> Vec<ClientMessageEvent> {
    let valid: Vec<Atom> = state_atoms
        .iter()
        .copied()
        .filter(|&atom| atom != 0)
        .collect();
    valid
        .chunks(2)
        .map(|pair| {
            let first = pair[0];
            let second = pair.get(1).copied().unwrap_or(0);
            ClientMessageEvent::new(
                32,
                window,
                net_wm_state,
                [action.as_u32(), first, second, EWMH_SOURCE_APPLICATION, 0],
            )
        })
        .collect()
}

/// Encodes an EWMH `_NET_WM_DESKTOP` `ClientMessage` event (EWMH §5.5).
pub(super) fn wm_desktop_client_message(
    window: X11Window,
    net_wm_desktop: Atom,
    desktop: u32,
) -> ClientMessageEvent {
    ClientMessageEvent::new(
        32,
        window,
        net_wm_desktop,
        [desktop, EWMH_SOURCE_APPLICATION, 0, 0, 0],
    )
}

/// Computes the `_NET_WM_STATE_STICKY` action and `_NET_WM_DESKTOP` target for
/// a [`HudSpaces`] mode.
pub(super) const fn spaces_plan(spaces: HudSpaces, current_desktop: Option<u32>) -> SpacesPlan {
    match spaces {
        HudSpaces::All => SpacesPlan {
            sticky_action: WmStateAction::Add,
            desktop: Some(EWMH_ALL_DESKTOPS),
        },
        HudSpaces::Current => SpacesPlan {
            sticky_action: WmStateAction::Remove,
            desktop: current_desktop,
        },
    }
}

/// Updates an existing `_NET_WM_STATE` atom list in place for unmapped or
/// override-redirect windows without clobbering unrelated state atoms.
pub(super) fn merge_wm_state_property(
    current: &[Atom],
    action: WmStateAction,
    targets: &[Atom],
) -> Vec<Atom> {
    let mut result: Vec<Atom> = current.iter().copied().filter(|&atom| atom != 0).collect();
    match action {
        WmStateAction::Add => {
            for &atom in targets {
                if atom != 0 && !result.contains(&atom) {
                    result.push(atom);
                }
            }
        }
        WmStateAction::Remove => {
            result.retain(|atom| !targets.contains(atom));
        }
        WmStateAction::Toggle => {
            for &atom in targets {
                if atom == 0 {
                    continue;
                }
                if let Some(pos) = result.iter().position(|&existing| existing == atom) {
                    result.remove(pos);
                } else {
                    result.push(atom);
                }
            }
        }
    }
    result
}

/// Returns whether EWMH properties should also be written directly on the
/// window (before the WM maps it, or when `override_redirect` bypasses WM
/// property ownership).
pub(super) fn should_write_properties_directly(
    map_state: MapState,
    override_redirect: bool,
) -> bool {
    map_state == MapState::UNMAPPED || override_redirect
}

fn decode_cardinal_u32(reply: &GetPropertyReply) -> Option<u32> {
    reply.value32()?.next()
}

fn decode_atom_list(reply: &GetPropertyReply) -> Vec<Atom> {
    reply
        .value32()
        .map(|iter| iter.collect())
        .unwrap_or_default()
}

fn update_wm_state_property<C: Connection>(
    conn: &C,
    window_id: X11Window,
    net_wm_state: Atom,
    action: WmStateAction,
    targets: &[Atom],
) -> Result<(), X11Error> {
    let current = conn
        .get_property(
            false,
            window_id,
            net_wm_state,
            AtomEnum::ATOM,
            0,
            MAX_STATE_ATOMS,
        )?
        .reply()?;
    let merged = merge_wm_state_property(&decode_atom_list(&current), action, targets);
    conn.change_property32(
        PropMode::REPLACE,
        window_id,
        net_wm_state,
        AtomEnum::ATOM,
        &merged,
    )?
    .ignore_error();
    Ok(())
}

fn send_root_client_message<C: Connection>(
    conn: &C,
    root: X11Window,
    event: ClientMessageEvent,
) -> Result<(), ConnectionError> {
    conn.send_event(false, root, ewmh_root_event_mask(), event)?
        .ignore_error();
    Ok(())
}

fn apply_floating_hud_on_conn<C: Connection>(
    conn: &C,
    window_id: X11Window,
) -> Result<(), X11Error> {
    // Pipeline atom interning and window inspection into a single X11 round trip.
    let atom_cookies = EwmhAtoms::intern_cookies(conn)?;
    let geom_cookie = conn.get_geometry(window_id)?;
    let attrs_cookie = conn.get_window_attributes(window_id)?;

    let atoms = atom_cookies.reply()?;
    let root = geom_cookie.reply()?.root;
    let attrs = attrs_cookie.reply()?;
    let states = atoms.floating_hud_states();

    if should_write_properties_directly(attrs.map_state, attrs.override_redirect) {
        update_wm_state_property(
            conn,
            window_id,
            atoms.net_wm_state,
            WmStateAction::Add,
            &states,
        )?;
    }
    for msg in wm_state_client_messages(window_id, atoms.net_wm_state, WmStateAction::Add, &states)
    {
        send_root_client_message(conn, root, msg)?;
    }
    conn.flush()?;
    Ok(())
}

fn apply_spaces_on_conn<C: Connection>(
    conn: &C,
    window_id: X11Window,
    spaces: HudSpaces,
) -> Result<(), X11Error> {
    let atom_cookies = EwmhAtoms::intern_cookies(conn)?;
    let geom_cookie = conn.get_geometry(window_id)?;
    let attrs_cookie = conn.get_window_attributes(window_id)?;

    let atoms = atom_cookies.reply()?;
    let root = geom_cookie.reply()?.root;
    let attrs = attrs_cookie.reply()?;

    let current_desktop = match spaces {
        HudSpaces::All => None,
        HudSpaces::Current => conn
            .get_property(
                false,
                root,
                atoms.net_current_desktop,
                AtomEnum::CARDINAL,
                0,
                1,
            )
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| decode_cardinal_u32(&reply)),
    };
    let plan = spaces_plan(spaces, current_desktop);
    let sticky = [atoms.net_wm_state_sticky];

    if should_write_properties_directly(attrs.map_state, attrs.override_redirect) {
        update_wm_state_property(
            conn,
            window_id,
            atoms.net_wm_state,
            plan.sticky_action,
            &sticky,
        )?;
        match plan.desktop {
            Some(desktop) => {
                conn.change_property32(
                    PropMode::REPLACE,
                    window_id,
                    atoms.net_wm_desktop,
                    AtomEnum::CARDINAL,
                    &[desktop],
                )?
                .ignore_error();
            }
            None => {
                conn.delete_property(window_id, atoms.net_wm_desktop)?
                    .ignore_error();
            }
        }
    }

    for msg in wm_state_client_messages(window_id, atoms.net_wm_state, plan.sticky_action, &sticky)
    {
        send_root_client_message(conn, root, msg)?;
    }
    if let Some(desktop) = plan.desktop {
        let msg = wm_desktop_client_message(window_id, atoms.net_wm_desktop, desktop);
        send_root_client_message(conn, root, msg)?;
    }
    conn.flush()?;
    Ok(())
}

pub(super) fn apply_floating_hud_on_display(
    display: Option<&str>,
    window_id: X11Window,
) -> Result<(), X11Error> {
    let (conn, _screen_num) = x11rb::connect(display)?;
    apply_floating_hud_on_conn(&conn, window_id)
}

pub(super) fn apply_spaces_on_display(
    display: Option<&str>,
    window_id: X11Window,
    spaces: HudSpaces,
) -> Result<(), X11Error> {
    let (conn, _screen_num) = x11rb::connect(display)?;
    apply_spaces_on_conn(&conn, window_id, spaces)
}

/// Configures the Linux HUD window for floating always-on-top display.
pub(super) fn configure_platform_window(window: &Window) {
    match window_target(window) {
        LinuxWindowTarget::X11(window_id) => {
            if let Err(error) = apply_floating_hud_on_display(None, window_id) {
                tracing::debug!(
                    window_id,
                    %error,
                    "Could not apply X11 EWMH floating HUD hints"
                );
            }
        }
        // Wayland `xdg_toplevel` does not permit clients to unilaterally assert
        // global always-on-top or skip-taskbar/pager states; degrade cleanly.
        LinuxWindowTarget::Wayland | LinuxWindowTarget::Unsupported => {}
    }
}

/// Configures whether the Linux HUD window follows every workspace or stays on
/// its current workspace.
pub(super) fn apply_spaces(window: &Window, spaces: HudSpaces) {
    match window_target(window) {
        LinuxWindowTarget::X11(window_id) => {
            if let Err(error) = apply_spaces_on_display(None, window_id, spaces) {
                tracing::debug!(
                    window_id,
                    ?spaces,
                    %error,
                    "Could not apply X11 EWMH workspace hints to HUD window"
                );
            }
        }
        // Wayland `xdg_toplevel` does not expose client-controlled workspace
        // pinning; keep it a clean no-op.
        LinuxWindowTarget::Wayland | LinuxWindowTarget::Unsupported => {}
    }
}
