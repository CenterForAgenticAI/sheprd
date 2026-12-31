//! The app's windows: the main one, Settings, and on a Mac the panel under
//! the menu bar item. Each shows an [`AppView`] at a page of its own.
//!
//! Linux has no menu bar item to come back from, so there closing the main
//! window quits.

#[cfg(target_os = "macos")]
mod menu_panel;

#[cfg(target_os = "macos")]
pub(crate) use menu_panel::toggle_panel;

use super::{
    Running,
    settings_page::Pane,
    shell::{AppView, Page},
    theme,
};
use chrono::Local;
use gpui::{
    ActivationPolicy, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity,
    Focusable as _, Pixels, Size, Styled as _, TitlebarOptions, Window, WindowBounds, WindowId,
    WindowOptions, point, px, size,
};
use gpui_kit::component::Root;
use sheprd_machine_broker_client::protocol::OnQuit;
#[cfg(not(target_os = "macos"))]
use sheprd_vm_menubar::clock::locale_is_twelve_hour as uses_twelve_hour_clock;
#[cfg(target_os = "macos")]
use sheprd_vm_menubar::macos::uses_twelve_hour_clock;
use sheprd_vm_menubar::{clock::Clock, model::MenuAction};
use std::{rc::Rc, time::Instant};

/// What the desktop entry is called, so that the desktop knows whose windows
/// these are.
const APP_ID: &str = "org.sheprd.SheprdVM";
/// Room around the panel for its shadow.
pub(crate) const PANEL_EDGE: Pixels = px(14.);
pub(crate) const PANEL_WIDTH: Pixels = px(388.);

/// Whether closing the main window quits, as nothing else shows the app.
const QUITS_WITH_WINDOW: bool = !cfg!(target_os = "macos");

/// An open window and what it shows.
#[derive(Clone)]
pub(crate) struct Open {
    window: AnyWindowHandle,
    view: Entity<AppView>,
}

/// Which windows are open.
#[derive(Default)]
pub(crate) struct Windows {
    main: Option<Open>,
    settings: Option<Open>,
    panel: Option<Open>,
    panel_closed: Option<Instant>,
}

/// What to do in a window once it is there.
type Arrange = Box<dyn FnOnce(&mut AppView, &mut Window, &mut Context<AppView>)>;

/// Brings the main window forward, opening it if it is closed, at `page` when
/// one is named.
pub(crate) fn open_main(page: Option<Page>, cx: &mut App) {
    main_window(
        Box::new(|view, _, cx| {
            if let Some(page) = page {
                view.open(page, cx);
            }
        }),
        cx,
    );
}

fn main_window(arrange: Arrange, cx: &mut App) {
    let open = cx.global::<Running>().windows.main.clone();
    let Some(arrange) = shown(open, arrange, cx) else {
        return;
    };
    let options = titled("Sheprd VM", size(px(1180.), px(740.)), cx);
    open_window(
        options,
        Page::Overview,
        |windows, open| {
            windows.main = Some(open);
        },
        arrange,
        cx,
    );
}

/// Brings the main window forward with the sheet about the update on offer.
pub(crate) fn open_update(cx: &mut App) {
    main_window(
        Box::new(|view, window, cx| view.arrive_at_update(window, cx)),
        cx,
    );
}

/// Runs `act` on the main window if it is open and currently active.
pub(crate) fn with_active_main(
    cx: &mut App,
    act: impl FnOnce(&mut AppView, &mut Window, &mut Context<AppView>) + 'static,
) {
    cx.defer(move |cx| {
        let Some(open) = cx.global::<Running>().windows.main.clone() else {
            return;
        };
        if cx.active_window() != Some(open.window) {
            return;
        }
        let _ = open.window.update(cx, |_, window, cx| {
            open.view.update(cx, |view, cx| act(view, window, cx));
        });
    });
}

/// Brings Settings forward, opening it if it is closed.
pub(crate) fn open_settings(cx: &mut App) {
    let open = cx.global::<Running>().windows.settings.clone();
    let Some(arrange) = shown(open, Box::new(|_, _, _| {}), cx) else {
        return;
    };
    let options = titled("Settings", size(px(760.), px(560.)), cx);
    open_window(
        options,
        Page::Settings(Pane::General),
        |windows, open| {
            windows.settings = Some(open);
        },
        arrange,
        cx,
    );
}

/// Shows an open window, or gives `arrange` back when there is none.
fn shown(open: Option<Open>, arrange: Arrange, cx: &mut App) -> Option<Arrange> {
    let Some(open) = open else {
        return Some(arrange);
    };
    let mut arrange = Some(arrange);
    let _ = open.window.update(cx, |_, window, cx| {
        window.activate_window();
        if let Some(arrange) = arrange.take() {
            open.view.update(cx, |view, cx| arrange(view, window, cx));
        }
    });
    if arrange.is_none() {
        cx.activate(true);
    }
    arrange
}

fn titled(title: &'static str, size_: Size<Pixels>, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size_, cx))),
        window_min_size: Some(size(px(860.).min(size_.width), px(520.).min(size_.height))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(18.))),
        }),
        app_owns_titlebar_drag: true,
        app_id: Some(APP_ID.to_owned()),
        ..WindowOptions::default()
    }
}

fn clock() -> Clock<Local> {
    Clock {
        zone: Local,
        twelve_hour: uses_twelve_hour_clock(),
    }
}

fn open_window(
    options: WindowOptions,
    page: Page,
    keep: fn(&mut Windows, Open),
    arrange: Arrange,
    cx: &mut App,
) {
    let controller = Rc::clone(&cx.global::<Running>().controller);
    let clock = clock();
    let panel = page == Page::Panel;
    let main = !panel && !matches!(page, Page::Settings(_));
    if !panel {
        // A Dock icon and menus come with a window, and leave with it.
        cx.set_activation_policy(ActivationPolicy::Regular);
    }
    let opening = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| AppView::new(page, controller, clock, window, cx));
        window
            .observe_window_appearance(|window, cx| theme::apply(window.appearance(), cx))
            .detach();
        let focus = view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        if QUITS_WITH_WINDOW && main {
            window.on_window_should_close(cx, |_, cx| {
                cx.defer(close_main);
                false
            });
        }
        view.update(cx, |view, cx| arrange(view, window, cx));
        let open = Open {
            window: window.window_handle(),
            view: view.clone(),
        };
        cx.defer(move |cx| keep(&mut cx.global_mut::<Running>().windows, open));
        cx.new(|cx| {
            let root = Root::new(view, window, cx);
            if panel {
                // Only its card shows.
                root.bg(gpui::transparent_black())
            } else {
                root
            }
        })
    });
    cx.spawn(async move |cx| match opening.await {
        // The panel takes the keyboard without bringing the app forward.
        Ok(_) if panel => {}
        Ok(_) => cx.update(|cx| cx.activate(true)),
        Err(error) => {
            tracing::error!(%error, "Could not open the window");
            cx.update(settle);
        }
    })
    .detach();
}

/// Closes `window`, as its button does.
pub(crate) fn close(window: &mut Window, cx: &mut App) {
    let main = cx.global::<Running>().windows.main.as_ref();
    if QUITS_WITH_WINDOW && main.is_some_and(|open| open.window == window.window_handle()) {
        cx.defer(close_main);
    } else {
        window.remove_window();
    }
}

/// Quits for a main window that was closed. Unlike quitting twice, closing
/// twice never cuts short the machines that shut down.
fn close_main(cx: &mut App) {
    if !cx.global::<Running>().controller.quit_requested() {
        quit(cx);
    }
}

/// Quits, or asks first what to do with the machines that run. A second quit
/// while it waits for machines leaves at once.
pub(crate) fn quit(cx: &mut App) {
    let controller = Rc::clone(&cx.global::<Running>().controller);
    if controller.quit_requested() {
        cx.quit();
        return;
    }
    let snapshot = controller.snapshot();
    let ask = snapshot.machines_end_with_app
        || snapshot
            .settings
            .as_ref()
            .is_some_and(|settings| settings.on_quit == OnQuit::Ask);
    let machines = snapshot.ended_by_quitting();
    if !ask || machines.is_empty() {
        controller.dispatch(MenuAction::Quit);
        return;
    }
    main_window(
        Box::new(move |view, window, cx| view.ask_quit(machines, window, cx)),
        cx,
    );
}

pub(crate) fn window_closed(id: WindowId, cx: &mut App) {
    let running = cx.global_mut::<Running>();
    let windows = &mut running.windows;
    let closed = |open: &Option<Open>| {
        open.as_ref()
            .is_some_and(|open| open.window.window_id() == id)
    };
    if closed(&windows.main) {
        windows.main = None;
        running.controller.watch_log(None);
    }
    if closed(&windows.settings) {
        windows.settings = None;
    }
    if closed(&windows.panel) {
        windows.panel = None;
        windows.panel_closed = Some(Instant::now());
        return;
    }
    settle(cx);
}

/// Whether the app shows a window, beside the panel.
pub(crate) fn any_open(cx: &App) -> bool {
    let windows = &cx.global::<Running>().windows;
    windows.main.is_some() || windows.settings.is_some()
}

/// Without a window the app is only its menu bar item again.
fn settle(cx: &mut App) {
    if any_open(cx) {
        return;
    }
    cx.global::<Running>().controller.watch_history(false);
    cx.set_activation_policy(ActivationPolicy::Accessory);
}
