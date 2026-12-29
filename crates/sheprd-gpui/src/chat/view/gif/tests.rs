#![allow(clippy::unwrap_used)]
use super::Gif;
use crate::config::Theme;
use crate::{
    config::StillMotion,
    motion::{Power, set_power, set_power_policy, set_system},
};
use gpui::{
    Context, IntoElement, Modifiers, Render, RenderImage, TestAppContext, VisualTestContext,
    Window, div, prelude::*, px,
};
use std::{sync::Arc, time::Duration};

/// Three frames of 100 ms.
struct Page(Arc<RenderImage>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::default();
        div()
            .id("page")
            .size(px(200.))
            .children(Gif::new(&self.0, (200., 200.), px(0.), &theme))
    }
}

fn animation(frames: usize, delay_ms: u32) -> Arc<RenderImage> {
    let frames: Vec<_> = (0..frames)
        .map(|_| {
            image::Frame::from_parts(
                image::RgbaImage::new(4, 4),
                0,
                0,
                image::Delay::from_numer_denom_ms(delay_ms, 1),
            )
        })
        .collect();
    Arc::new(RenderImage::new(frames))
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let texture = animation(3, 100);
    let (_, cx) = cx.add_window_view(|_, _| Page(texture));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx
}

struct Pair {
    first: Arc<RenderImage>,
    second: Arc<RenderImage>,
}

impl Render for Pair {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::default();
        div()
            .flex()
            .child(div().id("first").size(px(200.)).children(
                Gif::new(&self.first, (200., 200.), px(0.), &theme).map(|g| g.named("first")),
            ))
            .child(div().id("second").size(px(200.)).children(
                Gif::new(&self.second, (200., 200.), px(0.), &theme).map(|g| g.named("second")),
            ))
    }
}

fn shown_in(selectors: &[&'static str], cx: &mut VisualTestContext) -> usize {
    selectors
        .iter()
        .position(|name| cx.debug_bounds(name).is_some())
        .unwrap_or_else(|| panic!("no GIF frame visible among {selectors:?}"))
}

fn shown(cx: &mut VisualTestContext) -> usize {
    shown_in(
        &["chat-gif-frame-0", "chat-gif-frame-1", "chat-gif-frame-2"],
        cx,
    )
}

fn wait(ms: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn press_selector(selector: &'static str, cx: &mut VisualTestContext) {
    let button = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing GIF button {selector}"));
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext) {
    press_selector("chat-gif-button", cx);
}

const BATTERY: Power = Power {
    on_battery: true,
    low_power: true,
};

#[gpui::test]
fn it_loops_at_its_own_pace_on_battery_too(cx: &mut TestAppContext) {
    let cx = open(cx);
    cx.update(|_, cx| set_power(BATTERY, cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| cx.reduce_motion()));
    assert!(cx.debug_bounds("chat-gif-button").is_none());
    assert_eq!(shown(cx), 0);
    wait(60, cx);
    assert_eq!(shown(cx), 0);
    for frame in [1, 2, 0, 1] {
        wait(100, cx);
        assert_eq!(shown(cx), frame);
    }
}

#[gpui::test]
fn it_waits_for_play_where_less_motion_was_asked_for(cx: &mut TestAppContext) {
    let cx = open(cx);
    for ask in [true, false] {
        cx.update(|_, cx| {
            set_system(ask, cx);
            let policy = if ask {
                StillMotion::Auto
            } else {
                StillMotion::Always
            };
            set_power_policy(policy, cx);
        });
        cx.run_until_parked();
        let still = shown(cx);
        wait(500, cx);
        assert_eq!(shown(cx), still);
        press(cx);
        wait(100, cx);
        assert_eq!(shown(cx), (still + 1) % 3);
        press(cx);
        wait(500, cx);
        assert_eq!(shown(cx), (still + 1) % 3, "paused where it was");
    }
}

#[gpui::test]
fn it_rests_while_its_window_is_in_the_background(cx: &mut TestAppContext) {
    let cx = open(cx);
    cx.deactivate_window();
    cx.run_until_parked();
    let still = shown(cx);
    wait(500, cx);
    assert_eq!(shown(cx), still);
}

#[gpui::test]
fn multiple_gifs_keep_separate_playback_and_controls(cx: &mut TestAppContext) {
    const FIRST_FRAMES: &[&str] = &[
        "chat-gif-frame-first-0",
        "chat-gif-frame-first-1",
        "chat-gif-frame-first-2",
    ];
    const SECOND_FRAMES: &[&str] = &["chat-gif-frame-second-0", "chat-gif-frame-second-1"];

    let pair = Pair {
        first: animation(3, 100),
        second: animation(2, 250),
    };
    let (_, cx) = cx.add_window_view(|_, _| pair);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();

    // Independent frame counters and timers on battery.
    cx.update(|_, cx| set_power(BATTERY, cx));
    cx.run_until_parked();
    assert_eq!(shown_in(FIRST_FRAMES, cx), 0);
    assert_eq!(shown_in(SECOND_FRAMES, cx), 0);
    wait(100, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), 1);
    assert_eq!(shown_in(SECOND_FRAMES, cx), 0);
    wait(100, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), 2);
    assert_eq!(shown_in(SECOND_FRAMES, cx), 0);
    wait(60, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), 2);
    assert_eq!(shown_in(SECOND_FRAMES, cx), 1);
    wait(40, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), 0);
    assert_eq!(shown_in(SECOND_FRAMES, cx), 1);

    // Under reduced motion, starting or pausing one leaves the other unchanged.
    cx.update(|_, cx| set_system(true, cx));
    cx.run_until_parked();
    let first_still = shown_in(FIRST_FRAMES, cx);
    let second_still = shown_in(SECOND_FRAMES, cx);
    wait(500, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), first_still);
    assert_eq!(shown_in(SECOND_FRAMES, cx), second_still);

    press_selector("chat-gif-button-first", cx);
    wait(100, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), (first_still + 1) % 3);
    assert_eq!(shown_in(SECOND_FRAMES, cx), second_still);
    wait(200, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), first_still);
    assert_eq!(shown_in(SECOND_FRAMES, cx), second_still);

    press_selector("chat-gif-button-second", cx);
    wait(250, cx);
    assert_eq!(shown_in(SECOND_FRAMES, cx), (second_still + 1) % 2);

    press_selector("chat-gif-button-first", cx);
    let first_paused = shown_in(FIRST_FRAMES, cx);
    let second_running = shown_in(SECOND_FRAMES, cx);
    wait(250, cx);
    assert_eq!(shown_in(FIRST_FRAMES, cx), first_paused);
    assert_eq!(shown_in(SECOND_FRAMES, cx), (second_running + 1) % 2);
}

#[test]
fn a_still_picture_is_none() {
    let frame = image::Frame::new(image::RgbaImage::new(4, 4));
    let texture = Arc::new(RenderImage::new(vec![frame]));
    assert!(Gif::new(&texture, (4., 4.), px(0.), &Theme::default()).is_none());
}
