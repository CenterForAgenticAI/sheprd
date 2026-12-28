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

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let frame = || {
        image::Frame::from_parts(
            image::RgbaImage::new(4, 4),
            0,
            0,
            image::Delay::from_numer_denom_ms(100, 1),
        )
    };
    let texture = Arc::new(RenderImage::new(vec![frame(), frame(), frame()]));
    let (_, cx) = cx.add_window_view(|_, _| Page(texture));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx
}

fn shown(cx: &mut VisualTestContext) -> usize {
    (0..3)
        .find(|frame| {
            let name: &'static str =
                ["chat-gif-frame-0", "chat-gif-frame-1", "chat-gif-frame-2"][*frame];
            cx.debug_bounds(name).is_some()
        })
        .unwrap()
}

fn wait(ms: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext) {
    let button = cx.debug_bounds("chat-gif-button").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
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

#[test]
fn a_still_picture_is_none() {
    let frame = image::Frame::new(image::RgbaImage::new(4, 4));
    let texture = Arc::new(RenderImage::new(vec![frame]));
    assert!(Gif::new(&texture, (4., 4.), px(0.), &Theme::default()).is_none());
}
