#![allow(clippy::unwrap_used)]
use super::*;
use crate::sidebar::layout_tests::{fixture_window as base_window, full_draw};
use core::prelude::v1::test;
use gpui::{TestAppContext, VisualTestContext};

// These tests exercise the full-width bar and its hidden overlay. The
// one-row tests start with the default window instead.
fn fixture_window(window: &mut Window, cx: &mut Context<SheprdWindow>) -> SheprdWindow {
    let mut view = base_window(window, cx);
    view.config.header_layout = crate::config::HeaderLayout::TwoRows;
    view
}

fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let view = fixture_window(window, cx);
        view.focus.focus(window, cx);
        view
    })
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

#[cfg(any(target_os = "linux", windows))]
mod bar;
#[cfg(any(target_os = "linux", windows))]
mod cascade;
mod config_change;
#[cfg(any(target_os = "linux", windows))]
mod dragging;
#[cfg(any(target_os = "linux", windows))]
mod hidden;
mod navigation;
mod no_bar_to_toggle;
#[cfg(any(target_os = "linux", windows))]
mod one_row;
#[cfg(any(target_os = "linux", windows))]
mod resizing;
#[cfg(any(target_os = "linux", windows))]
mod shortcut_labels;
