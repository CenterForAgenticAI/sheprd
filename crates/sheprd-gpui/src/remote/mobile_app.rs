//! The phone apps, and the button that offers one: filled in its platform's
//! color with its logo, so nobody misses that Sheprd is on phones too.
//! Settings > Remote control and the pairing window show the same one.

use crate::{config::corners, direction::Logical};
use gpui::{prelude::*, *};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MobileApp {
    Iphone,
    Android,
}

impl MobileApp {
    /// The page on `sheprd.org` that offers it: the current TestFlight
    /// invite, or the steps to join the Android beta on Google Play.
    pub(crate) fn url(self) -> &'static str {
        match self {
            Self::Iphone => "https://sheprd.org/testflight/",
            Self::Android => "https://sheprd.org/android/",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Iphone => "icons/platforms/apple.svg",
            Self::Android => "icons/platforms/android.svg",
        }
    }

    /// The platform's color and the text that reads on it. Fixed, as a
    /// brand's are, so they stand out in every theme.
    fn colors(self) -> (u32, u32) {
        match self {
            Self::Iphone => (0x0071e3, 0xffffff),
            Self::Android => (0x3ddc84, 0x06210f),
        }
    }

    /// A button that opens [`Self::url`], with `note` under `title`.
    pub(crate) fn badge(self, id: &'static str, title: String, note: String) -> Stateful<Div> {
        let (fill, ink) = self.colors();
        div()
            .id(id)
            .debug_selector(move || id.into())
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_description(note.clone())
            .row()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(corners::PANEL))
            .bg(rgb(fill))
            .text_color(rgb(ink))
            .cursor_pointer()
            .hover(|badge| badge.opacity(0.85))
            .child(
                svg()
                    .path(self.icon())
                    .size(px(22.))
                    .flex_none()
                    .text_color(rgb(ink)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_size(px(11.)).line_height(px(14.)).child(note)),
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(self.url());
            })
    }
}
