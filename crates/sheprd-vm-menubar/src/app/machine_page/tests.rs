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
            sandbox: false,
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

#[gpui::test]
fn a_running_sandbox_has_power_but_no_screen_actions(cx: &mut TestAppContext) {
    let handle = open_view(cx, MachineState::Running);
    handle
        .update(cx, |view, window, cx| {
            view.data.snapshot.machines[0].sandbox = true;
            let machine = view.machine("vm-film").unwrap();
            let colors = theme::Palette::new(false);
            view.toggle_expanded(cx);
            assert_eq!(view.screen_layout, ScreenLayout::Normal);
            assert!(!view.is_expanded_running("vm-film"));
            assert!(
                view.screen_buttons(&machine, window, &colors, cx)
                    .is_empty()
            );
            assert!(view.primary_button(&machine, &colors, cx).is_none());
            assert_eq!(view.power_buttons(&machine, &colors, cx).len(), 1);
            view.capture_screen(window, cx);
            assert!(!view.capturing && view.toast.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn creating_a_sandbox_shows_progress_immediately_and_blocks_another_install(
    cx: &mut TestAppContext,
) {
    use crate::app::sheets::Source;

    let handle = open_view(cx, MachineState::Stopped);
    handle
        .update(cx, |view, window, cx| {
            view.ask_new_machine(Some(Source::Sandbox), window, cx);
            view.submit_sheet(window, cx);
            assert_eq!(view.page, Page::Overview);
            assert!(view.sheet.is_none());
            assert!(view.installing());
            assert_eq!(view.pending("install/").unwrap().label, "Preparing…");
            view.ask_new_machine(Some(Source::Sandbox), window, cx);
            view.submit_sheet(window, cx);
            assert!(view.sheet.is_some());
        })
        .unwrap();
}

#[test]
fn the_sandbox_command_targets_the_app_socket_and_quotes_shell_arguments() {
    let snapshot = BrokerSnapshot {
        broker_bin_path: "/Applications/Sheprd VM.app/broker".into(),
        socket_display: "/tmp/it's $(private)/broker.sock".into(),
        ..BrokerSnapshot::default()
    };
    assert_eq!(
        super::sandbox_command(&snapshot, "build-2"),
        r"'/Applications/Sheprd VM.app/broker' sandbox run build-2 --socket '/tmp/it'\''s $(private)/broker.sock' -- uname -a"
    );
}

#[gpui::test]
fn replacing_a_selected_sandbox_template_blocks_desktop_creation(cx: &mut TestAppContext) {
    use sheprd_machine_broker_client::protocol::ImageInfo;
    let handle = open_view(cx, MachineState::Stopped);
    handle
        .update(cx, |view, window, cx| {
            view.data.snapshot.images.push(ImageInfo {
                name: "ci".into(),
                guest_os: GuestOs::Linux,
                sandbox: true,
                disk_bytes: 1,
            });
            let template = crate::app::sheets::Source::from(&view.data.snapshot.images[0]);
            view.ask_new_machine(Some(template), window, cx);
            view.data.snapshot.images[0].sandbox = false;
            view.submit_sheet(window, cx);
            assert!(view.sheet.is_some());
            assert!(view.pending("ci").is_none());
            view.data.snapshot.images[0].sandbox = true;
            view.submit_sheet(window, cx);
            assert!(view.sheet.is_none());
            assert!(view.pending("ci").is_some());
        })
        .unwrap();
}
