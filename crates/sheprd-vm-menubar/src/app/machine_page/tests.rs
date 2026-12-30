#![allow(clippy::unwrap_used)]

use crate::app::{
    ExitExpanded,
    shell::{AppView, Data, Page, ScreenLayout},
    theme,
};
use chrono::Local;
use gpui::{Focusable as _, KeyBinding, TestAppContext, VisualTestContext, WindowAppearance};
use sheprd_machine_broker_client::protocol::{GuestOs, MachineInfo, MachineState};
use sheprd_vm_menubar::{clock::Clock, model::BrokerSnapshot};

fn sample_data(state: MachineState) -> Data {
    let snapshot = BrokerSnapshot {
        connected: true,
        machines: vec![MachineInfo {
            network: Default::default(),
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
        agent_log: None,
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
            // Repeated sync frames without a fullscreen change are idempotent.
            assert!(!view.sync_fullscreen(window));
            assert_eq!(view.screen_layout, ScreenLayout::Normal);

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
fn escape_key_exits_expanded_mode_from_focused_window(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.bind_keys([KeyBinding::new(
            "escape",
            ExitExpanded,
            Some("ExpandedMachine"),
        )]);
    });
    let handle = open_view(cx, MachineState::Running);
    let view = handle.entity(cx).unwrap();
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    visual.update(|window, cx| {
        let focus = view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        view.update(cx, |view, cx| {
            view.toggle_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Expanded);
        });
    });
    visual.run_until_parked();
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    visual.read(|cx| {
        assert_eq!(view.read(cx).screen_layout, ScreenLayout::Normal);
    });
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
