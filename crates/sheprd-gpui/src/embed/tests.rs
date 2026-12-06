use super::*;
use crate::sidebar::layout_tests::fixture_window;
use gpui::{IntoElement, ParentElement as _, TestAppContext, div, px};

/// A host's window: a sidebar region beside the main view.
struct Shell {
    main: AnyView,
    region: AnyView,
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .child(div().w(px(280.)).h_full().child(self.region.clone()))
            .child(div().flex_1().h_full().child(self.main.clone()))
    }
}

fn renders(cx: &mut gpui::VisualTestContext) -> usize {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        cx.default_global::<RegionRenders>().0
    })
}

#[gpui::test]
fn a_cached_region_skips_terminal_frames_and_follows_the_window(cx: &mut TestAppContext) {
    let mut main = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.hosted = true;
            view
        });
        main = Some(view.clone());
        let host = Host {
            window: view.clone(),
        };
        Shell {
            main: host.main(),
            region: host.region(Region::Worktrees, cx),
        }
    });
    let Some(main) = main else {
        panic!("the window view was not built");
    };
    let first = renders(cx);
    assert!(first > 0, "the region draws at first");

    // Terminal output only redraws the surface: the rows are reused.
    for _ in 0..3 {
        main.update(cx, |view, cx| view.redraw_terminal(cx));
        assert_eq!(renders(cx), first);
    }

    main.update(cx, |_, cx| cx.notify());
    let notified = renders(cx);
    assert!(
        notified > first,
        "a change to the window draws the rows again"
    );

    let sidebar = cx.update(|_, cx| main.read(cx).sidebar_view.clone());
    sidebar.update(cx, |_, cx| cx.notify());
    assert!(
        renders(cx) > notified,
        "so does a change to the sidebar alone"
    );
}
