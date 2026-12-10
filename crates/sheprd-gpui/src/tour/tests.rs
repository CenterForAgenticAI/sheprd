use super::*;

mod chrome;
mod feature_flag;
mod offer;
mod stage;
mod window;

/// A window laid out left to right: a 44 px activity bar and a sidebar in
/// a 300 px column under a 40 px title bar, then the terminals, with a
/// 30 px tab strip and a 24 px status bar, in an 1000 by 700 window.
fn layout() -> Chrome {
    Chrome {
        body: Bounds::new(point(px(0.), px(40.)), size(px(1000.), px(660.))),
        column: Bounds::new(point(px(300.), px(40.)), size(px(700.), px(660.))),
        activity_bar: true,
        tabs: Some(Bounds::new(
            point(px(300.), px(40.)),
            size(px(700.), px(30.)),
        )),
        status_bar: Some(24.),
    }
}

/// A tour opened at `chapter`, with a focus handle from a test app.
fn opened(chapter: Chapter, cx: &mut gpui::TestAppContext) -> Tour {
    let mut tour = cx.update(|cx| Tour::new(cx.focus_handle()));
    tour.open(chapter);
    tour
}
