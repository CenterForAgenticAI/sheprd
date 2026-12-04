//! The Herdr desktop app's spaces show before any Herdr 2 tab: the window
//! joins this computer's core to read them, and never starts one.

use crate::{
    SheprdWindow,
    core_terminals::{Error, Hub, Start},
    sidebar::layout_tests::{SidebarFixture, fixture_window},
};
use gpui::{Entity, TestAppContext, VisualTestContext, prelude::*};
use std::sync::Mutex;

static ASKED: Mutex<Vec<Start>> = Mutex::new(Vec::new());

fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| fixture_window(window, cx));
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    (view, cx)
}

#[gpui::test]
fn reading_herdrs_spaces_joins_this_computers_core_without_starting_it(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.hub = Hub::with_join(|start| {
                if let Ok(mut asked) = ASKED.lock() {
                    asked.push(start);
                }
                Err(Error::NotBundled)
            });
            view.sync_herdr_app(cx);
        })
    });
    assert_eq!(
        view.read_with(cx, |view, _| view.core_terminals.hub.dials()),
        1
    );
    // The attempt runs on a thread of its own.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ASKED.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(*ASKED.lock().unwrap(), [Start::Join]);
}
