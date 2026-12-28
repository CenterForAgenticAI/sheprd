#![allow(clippy::unwrap_used)]

use crate::app::{
    shell::{AppView, Data, Page, ScreenLayout},
    theme,
};
use chrono::Local;
use gpui::{TestAppContext, WindowAppearance};
use sheprd_machine_broker_client::protocol::{GuestOs, MachineInfo, MachineState};
use sheprd_vm_menubar::{clock::Clock, model::BrokerSnapshot};

fn sample_data(state: MachineState) -> Data {
    let snapshot = BrokerSnapshot {
        connected: true,
        machines: vec![MachineInfo {
            name: "vm-film".into(),
            guest_os: GuestOs::Macos,
            state,
            saved: false,
            ready: true,
            disk_bytes: 46 * 1024 * 1024 * 1024,
            driver: None,
            watchers: 0,
            disposable: false,
            source_image: None,
            parked: None,
        }],
        ..BrokerSnapshot::default()
    };
    Data {
        snapshot,
        history: None,
        now_ms: 0,
    }
}

fn open_view(cx: &mut TestAppContext, state: MachineState) -> gpui::WindowHandle<AppView> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(WindowAppearance::Light, cx);
    });
    cx.add_window(|_, cx| {
        let clock = Clock {
            zone: Local,
            twelve_hour: false,
        };
        let mut view = AppView::with_data(sample_data(state), clock, cx);
        view.page = Page::Machine("vm-film".into());
        view
    })
}

#[gpui::test]
fn expanded_mode_only_activates_on_running_machine_and_resets_on_navigation(
    cx: &mut TestAppContext,
) {
    let stopped = open_view(cx, MachineState::Stopped);
    stopped
        .update(cx, |view, _, cx| {
            view.toggle_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Normal);
            assert!(!view.is_expanded_running("vm-film"));
        })
        .unwrap();

    let running = open_view(cx, MachineState::Running);
    running
        .update(cx, |view, _, cx| {
            assert_eq!(view.screen_layout, ScreenLayout::Normal);
            view.toggle_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Expanded);
            assert!(view.is_expanded_running("vm-film"));

            // Navigating away leaves expanded mode cleanly.
            view.open(Page::Overview, cx);
            assert_eq!(view.screen_layout, ScreenLayout::Normal);

            // Re-enter and exit explicitly.
            view.open(Page::Machine("vm-film".into()), cx);
            view.toggle_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Expanded);
            view.exit_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Normal);
        })
        .unwrap();
}

#[gpui::test]
fn fullscreen_expands_running_vm_and_restores_previous_layout(cx: &mut TestAppContext) {
    let handle = open_view(cx, MachineState::Running);
    handle
        .update(cx, |view, window, cx| {
            assert!(!window.is_fullscreen());
            view.toggle_fullscreen_screen(window, cx);
            assert!(window.is_fullscreen());
            assert_eq!(view.screen_layout, ScreenLayout::Expanded);
            assert!(view.expanded_for_fullscreen);

            // Exiting full screen restores Normal because full screen entered Expanded.
            view.toggle_fullscreen_screen(window, cx);
            assert!(!window.is_fullscreen());
            assert_eq!(view.screen_layout, ScreenLayout::Normal);
            assert!(!view.expanded_for_fullscreen);

            // Manually expanding before full screen preserves Expanded when exiting full screen.
            view.toggle_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Expanded);
            view.toggle_fullscreen_screen(window, cx);
            assert!(window.is_fullscreen());
            assert!(!view.expanded_for_fullscreen);
            view.toggle_fullscreen_screen(window, cx);
            assert!(!window.is_fullscreen());
            assert_eq!(view.screen_layout, ScreenLayout::Expanded);
        })
        .unwrap();
}

#[gpui::test]
fn capture_without_live_frame_does_not_stick_in_capturing_state(cx: &mut TestAppContext) {
    let handle = open_view(cx, MachineState::Running);
    handle
        .update(cx, |view, window, cx| {
            view.capture_screen(window, cx);
            assert!(!view.capturing);
        })
        .unwrap();
}
