//! Singleton lifecycle for opening and focusing the Settings window.
// i18n: migrated
use super::{Place, Section, SettingsWindow, host};
use crate::SheprdWindow;
use gpui::{prelude::*, *};

#[derive(Default)]
pub(super) struct SettingsWindowHandle {
    pub(super) window: Option<WindowHandle<SettingsWindow>>,
    pub(super) model: Option<WeakEntity<SettingsWindow>>,
    pub(super) quit: host::Quit,
}
impl Global for SettingsWindowHandle {}

/// Opens Settings for this computer.
pub(crate) fn open(source: WeakEntity<SheprdWindow>, cx: &mut App) {
    open_place(source, Place::Here, cx);
}

/// Opens Settings at Chat, where agents are installed and signed in to.
#[cfg(not(test))]
pub(crate) fn open_chat(source: WeakEntity<SheprdWindow>, cx: &mut App) {
    open(source, cx);
    once_open(
        |view, window, cx| view.select_section(Section::Chat, window, cx),
        cx,
    );
}

/// Opens Settings for `place`, or switches the open window to it.
pub(crate) fn open_place(source: WeakEntity<SheprdWindow>, place: Place, cx: &mut App) {
    cx.defer(move |cx| open_now(source, place, cx));
}

/// Runs `f` in the Settings window once what [`open`] asked for is open; not
/// at all when it could not open.
pub(super) fn once_open(
    f: impl FnOnce(&mut SettingsWindow, &mut Window, &mut Context<SettingsWindow>) + 'static,
    cx: &mut App,
) {
    // Queued after `open`'s own deferred work, so it has asked by then.
    cx.defer(move |cx| {
        crate::opening::settled(
            move |cx| {
                once_switched(
                    move |cx| {
                        let Some(handle) = cx.default_global::<SettingsWindowHandle>().window
                        else {
                            return;
                        };
                        let _ = handle.update(cx, f);
                    },
                    cx,
                );
            },
            cx,
        );
    });
}

/// How often to look whether a window saving before it switches place has.
const SWITCH_POLL: std::time::Duration = std::time::Duration::from_millis(20);

/// Runs `f` once the window shows the place it was last asked for, or could
/// not leave the one it shows.
pub(super) fn once_switched(f: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let switching = cx
        .default_global::<SettingsWindowHandle>()
        .window
        .is_some_and(|handle| handle.read(cx).is_ok_and(|view| view.next.is_some()));
    if !switching {
        return f(cx);
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SWITCH_POLL).await;
        cx.update(|cx| once_switched(f, cx));
    })
    .detach();
}

pub(super) fn open_now(source: WeakEntity<SheprdWindow>, place: Place, cx: &mut App) {
    crate::opening::settled(
        move |cx| {
            let model = place.clone();
            open_settled(source, place, cx, move |view, window, cx| {
                start(view, model, window, cx)
            })
        },
        cx,
    );
}

/// Loads what a new model shows.
fn start(
    view: &mut SettingsWindow,
    place: Place,
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) {
    if let Place::Host(place) = place {
        view.show_host(place, cx);
    }
    view.initialize_theme_browser(window, cx);
    view.initialize_controls(cx);
    if view.host.is_some() {
        view.open_host(cx);
        return;
    }
    // Tests that switch places have no settings files of their own to load.
    #[cfg(test)]
    if cx.has_global::<host::TestIo>() {
        return;
    }
    #[cfg(any(windows, target_os = "linux"))]
    view.refresh_launch_at_login(None, cx);
    view.reload(cx);
    view.watch_config(cx);
}

#[cfg(test)]
pub(super) fn open_with(
    source: WeakEntity<SheprdWindow>,
    cx: &mut App,
    initialize: impl FnOnce(&mut SettingsWindow, &mut Window, &mut Context<SettingsWindow>) + 'static,
) {
    crate::opening::settled(
        move |cx| open_settled(source, Place::Here, cx, initialize),
        cx,
    );
}

/// Replaces what the window shows with `section` of `place`. The model it
/// showed has nothing left to save.
pub(super) fn show(
    source: WeakEntity<SheprdWindow>,
    place: Place,
    section: Section,
    search: Option<super::search::SearchState>,
    window: &mut Window,
    cx: &mut App,
) {
    window.set_window_title(&host::title(&place));
    let model = window.replace_root(cx, |window, cx| {
        let mut view = SettingsWindow::new(source.clone(), cx);
        start(&mut view, place, window, cx);
        view
    });
    attach(&model, source, window, cx);
    model.update(cx, |view, cx| {
        let section = if view.offers(section) {
            section
        } else {
            Section::General
        };
        view.select_section(section, window, cx);
        view.nav_back.clear();
        if let Some(search) = search {
            view.restore_search(search, cx);
        }
        view.sync_places(cx);
        view.focus_search(window, cx);
    });
}

/// Ties `model`, the window's root, to the window.
fn attach(
    model: &Entity<SettingsWindow>,
    source: WeakEntity<SheprdWindow>,
    window: &mut Window,
    cx: &mut App,
) {
    model.update(cx, |view, cx| {
        view.retarget_source(source, cx);
        #[cfg(any(windows, target_os = "linux"))]
        view.watch_launch_at_login(window, cx);
        view._appearance = Some(cx.observe_window_appearance(window, |view, _, cx| {
            view.apply_window_appearance(cx);
        }));
    });
    let weak = model.downgrade();
    window.on_window_should_close(cx, move |window, cx| {
        weak.update(cx, |view, cx| view.should_close(window, cx))
            .unwrap_or(true)
    });
    model.update(cx, |view, cx| view.focus_search(window, cx));
    cx.default_global::<SettingsWindowHandle>().model = Some(model.downgrade());
}

fn open_settled(
    source: WeakEntity<SheprdWindow>,
    place: Place,
    cx: &mut App,
    initialize: impl FnOnce(&mut SettingsWindow, &mut Window, &mut Context<SettingsWindow>) + 'static,
) {
    if let Some(handle) = cx.default_global::<SettingsWindowHandle>().window
        && handle
            .update(cx, |view, window, cx| {
                view.retarget_source(source.clone(), cx);
                view.request_place(place.clone(), view.section, true, window, cx);
                view.focus_search(window, cx);
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    // A detached save retains this model after close. Reopening must not create
    // a second editor with a stale baseline while that write is still running.
    let retained = cx
        .default_global::<SettingsWindowHandle>()
        .model
        .as_ref()
        .and_then(WeakEntity::upgrade)
        .filter(|model| model.read(cx).place().same(&place));
    let bounds = Bounds::centered(None, size(px(960.), px(780.)), cx);
    crate::opening::window(
        crate::aux_window::options(bounds, size(px(680.), px(560.)), &host::title(&place)),
        move |window, cx| {
            crate::taskbar::mark(window, cx);
            let model = retained.unwrap_or_else(|| {
                cx.new(|cx| {
                    let mut view = SettingsWindow::new(source.clone(), cx);
                    initialize(&mut view, window, cx);
                    view
                })
            });
            attach(&model, source, window, cx);
            model
        },
        |opened, cx| match opened {
            Ok(handle) => cx.default_global::<SettingsWindowHandle>().window = Some(handle),
            Err(_) => tracing::error!("Unable to open Settings window"),
        },
        cx,
    );
}
