//! The app: its windows, drawn with GPUI, and on a Mac the item in the menu
//! bar.

pub(crate) mod activity_page;
pub(crate) mod agent_log_page;
pub(crate) mod agent_log_setup;
pub(crate) mod agents_page;
pub(crate) mod alerts;
pub(crate) mod assets;
pub(crate) mod handoff;
pub(crate) mod hosts_page;
pub(crate) mod images_page;
pub(crate) mod install;
pub(crate) mod live_screen;
pub(crate) mod machine_page;
pub(crate) mod overview_page;
pub(crate) mod panel;
mod recordings;
pub(crate) mod screens;
pub(crate) mod settings_page;
pub(crate) mod sheets;
pub(crate) mod shell;
#[cfg(target_os = "macos")]
pub(crate) mod shortcut;
pub(crate) mod sidebar;
pub(crate) mod theme;
pub(crate) mod toast;
pub(crate) mod update;
pub(crate) mod widgets;
pub(crate) mod windows;

use gpui::{App, KeyBinding, Menu, MenuItem, OsAction, actions};
#[cfg(target_os = "macos")]
use sheprd_vm_menubar::macos::StatusBar;
use sheprd_vm_menubar::{
    controller::{ControllerConfig, MenuController},
    updates::Updates,
};
use std::rc::Rc;

actions!(
    sheprd_vm,
    [
        CaptureScreen,
        CloseSheet,
        CloseWindow,
        ExitExpanded,
        Hide,
        HideOthers,
        Minimize,
        Quit,
        ShowSettings,
        ShowWindow,
        SubmitSheet,
        ToggleExpanded,
        ToggleFullScreen
    ]
);

/// What lives as long as the app does.
struct Running {
    controller: Rc<MenuController>,
    windows: windows::Windows,
    updates: Rc<Updates>,
    #[cfg(target_os = "macos")]
    _status_bar: Option<StatusBar>,
}

impl gpui::Global for Running {}

/// Runs the app until the person quits it. `show_window` opens the window at
/// once, as for someone who opened the app rather than logged in.
pub(crate) fn run(config: ControllerConfig, show_window: bool) {
    let application = gpui_platform::application().with_assets(assets::Assets);
    // No Dock icon until a window is open.
    #[cfg(target_os = "macos")]
    let application = application.with_windowing(gpui::WindowingRequest::Headless);
    application.on_reopen(|cx| windows::open_main(None, cx));
    application.run(move |cx| {
        gpui_kit::init(cx);
        theme::apply(cx.window_appearance(), cx);
        set_menus(cx);

        let updates = Rc::new(Updates::start(&config.tokens_path));
        // An update brings back the window it closed, and only that.
        let show_window = updates.reopen().unwrap_or(show_window);
        let controller = Rc::new(MenuController::start(config));
        #[cfg(target_os = "macos")]
        let leaving = Rc::clone(&updates);
        // AppKit calls while GPUI may be busy, so presses wait here.
        #[cfg(target_os = "macos")]
        let (requests, presses) = async_channel::unbounded();
        #[cfg(target_os = "macos")]
        let status_bar = StatusBar::install(
            Rc::clone(&controller),
            Box::new(move |anchor| {
                let _ = requests.try_send(anchor);
            }),
            Box::new(move || leaving.finish()),
        );
        cx.set_global(Running {
            controller: Rc::clone(&controller),
            windows: windows::Windows::default(),
            updates,
            #[cfg(target_os = "macos")]
            _status_bar: status_bar,
        });
        #[cfg(not(target_os = "macos"))]
        attend(Rc::clone(&controller), cx);
        #[cfg(target_os = "macos")]
        cx.spawn(async move |cx| {
            while let Ok(anchor) = presses.recv().await {
                cx.update(|cx| windows::toggle_panel(anchor, cx));
            }
        })
        .detach();
        cx.on_window_closed(|cx, id| windows::window_closed(id, cx))
            .detach();
        alerts::start(controller, cx);
        if show_window {
            windows::open_main(None, cx);
        }
    });
}

/// Does what the menu bar item does on a Mac besides showing itself: copies
/// what the worker has for the clipboard, and quits once it is done.
#[cfg(not(target_os = "macos"))]
fn attend(controller: Rc<MenuController>, cx: &App) {
    use std::time::Duration;
    /// How often it looks.
    const TICK: Duration = Duration::from_millis(100);
    /// How long letting go of the machines may take.
    const CLEANUP_CAP: Duration = Duration::from_secs(5);
    /// How long shutting them down may take.
    const WORK_CAP: Duration = Duration::from_secs(200);
    cx.spawn(async move |cx| {
        let mut waited = Duration::ZERO;
        loop {
            cx.background_executor().timer(TICK).await;
            if let Some(text) = controller.take_clipboard() {
                cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)));
            }
            if !controller.quit_requested() {
                continue;
            }
            waited += TICK;
            let cap = if controller.is_finishing() {
                WORK_CAP
            } else {
                CLEANUP_CAP
            };
            if controller.is_finished() || waited >= cap {
                cx.update(|cx| cx.quit());
                break;
            }
        }
    })
    .detach();
}

/// The keys of the app's own shortcuts, which a guest gets while the person
/// drives it.
#[cfg(target_os = "linux")]
const SHORTCUTS: [&str; 9] = [
    "ctrl-q",
    "ctrl-w",
    "ctrl-m",
    "ctrl-0",
    "ctrl-,",
    "ctrl-\\",
    "escape",
    CAPTURE_KEYS,
    FULLSCREEN_KEYS,
];

const FULLSCREEN_KEYS: &str = if cfg!(target_os = "macos") {
    "ctrl-cmd-f"
} else {
    "f11"
};
const CAPTURE_KEYS: &str = if cfg!(target_os = "macos") {
    "shift-cmd-s"
} else {
    "ctrl-shift-s"
};

/// The platform's main modifier with `key`.
macro_rules! shortcut {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

fn set_menus(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
    ]);
    cx.bind_keys([
        KeyBinding::new(shortcut!("q"), Quit, None),
        KeyBinding::new(shortcut!("w"), CloseWindow, None),
        KeyBinding::new(shortcut!("m"), Minimize, None),
        KeyBinding::new(shortcut!("0"), ShowWindow, None),
        KeyBinding::new(shortcut!(","), ShowSettings, None),
        KeyBinding::new(shortcut!("\\"), ToggleExpanded, None),
        KeyBinding::new(FULLSCREEN_KEYS, ToggleFullScreen, None),
        KeyBinding::new(CAPTURE_KEYS, CaptureScreen, None),
        KeyBinding::new("escape", ExitExpanded, Some("ExpandedMachine")),
        KeyBinding::new("escape", CloseWindow, Some("Panel")),
        KeyBinding::new("escape", CloseSheet, Some("Sheet")),
        KeyBinding::new("enter", SubmitSheet, Some("Sheet")),
    ]);
    #[cfg(target_os = "linux")]
    cx.bind_keys(live_screen::bindings());
    // The worker lets go of its leases first; the menu bar item then quits.
    cx.on_action(|_: &Quit, cx| cx.defer(windows::quit));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowSettings, cx| cx.defer(windows::open_settings));
    cx.on_action(|_: &ShowWindow, cx| cx.defer(|cx| windows::open_main(None, cx)));
    cx.on_action(|_: &CloseWindow, cx| {
        with_active_window(cx, windows::close);
    });
    cx.on_action(|_: &Minimize, cx| {
        with_active_window(cx, |window, _| window.minimize_window());
    });
    cx.on_action(|_: &ToggleExpanded, cx| {
        windows::with_active_main(cx, |view, _, cx| view.toggle_expanded(cx));
    });
    cx.on_action(|_: &ToggleFullScreen, cx| {
        windows::with_active_main(cx, |view, window, cx| {
            view.toggle_fullscreen_screen(window, cx);
        });
    });
    cx.on_action(|_: &CaptureScreen, cx| {
        windows::with_active_main(cx, |view, window, cx| view.capture_screen(window, cx));
    });
    cx.set_menus([
        Menu::new("Sheprd VM").items([
            MenuItem::action("Settings…", ShowSettings),
            MenuItem::separator(),
            MenuItem::action("Hide Sheprd VM", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::separator(),
            MenuItem::action("Quit Sheprd VM", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", gpui_kit::component::input::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", gpui_kit::component::input::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", gpui_kit::component::input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", gpui_kit::component::input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", gpui_kit::component::input::Paste, OsAction::Paste),
            MenuItem::os_action(
                "Select All",
                gpui_kit::component::input::SelectAll,
                OsAction::SelectAll,
            ),
        ]),
        Menu::new("View").items([
            MenuItem::action("Larger Screen", ToggleExpanded),
            MenuItem::action("Enter Full Screen", ToggleFullScreen),
            MenuItem::separator(),
            MenuItem::action("Capture Full-Size Screenshot", CaptureScreen),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Close Window", CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Sheprd VM", ShowWindow),
        ]),
    ]);
}

fn with_active_window(cx: &mut App, act: impl FnOnce(&mut gpui::Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            let _ = window.update(cx, |_, window, cx| act(window, cx));
        }
    });
}
