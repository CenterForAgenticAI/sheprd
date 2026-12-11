//! Sheprd's own announcement (`crate::announcements`), drawn as a full-width
//! strip under the title bar of every window until closed: hard to miss, and
//! it never covers a terminal. Closing it hides it in every window at once.
//! One line until its text is clicked, which shows all of it; its controls
//! are tab stops of the title bar's keyboard region, just above it.
// i18n: migrated
use super::{SheprdWindow, chrome_focus::Region};
use crate::{announcements::Announcements, i18n::fl, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_announcements::{Level, MAX_BODY, MAX_LABEL, MAX_TITLE, Message};

/// The widest the link may grow, leaving the title and Close room in a
/// narrow window.
const LINK_MAX_WIDTH: f32 = 200.;
/// The tallest the expanded text grows before it scrolls, so a long notice
/// never pushes the terminal out of a short window.
const EXPANDED_MAX_HEIGHT: f32 = 160.;
/// How far an arrow key scrolls the expanded text.
const LINE_STEP: f32 = 20.;

/// Where `key` moves the expanded text's scroll offset, which runs from 0
/// down to `-max`; `None` for a key that does not scroll it.
fn scrolled(key: &str, offset: Pixels, max: Pixels) -> Option<Pixels> {
    let page = px(EXPANDED_MAX_HEIGHT - LINE_STEP);
    let next = match key {
        "down" => offset - px(LINE_STEP),
        "up" => offset + px(LINE_STEP),
        "pagedown" | "space" => offset - page,
        "pageup" => offset + page,
        "home" => px(0.),
        "end" => -max,
        _ => return None,
    };
    Some(next.clamp(-max, px(0.)))
}

/// The ANSI palette slot each level takes its color from, and its glyph.
fn look(level: Level) -> (usize, &'static str) {
    match level {
        Level::Info => (4, "i"),
        Level::Warning => (3, "!"),
        Level::Critical => (1, "!"),
    }
}

impl SheprdWindow {
    /// The strip, or nothing when no message shows. `leading` clears the
    /// traffic lights when nothing above it does.
    pub(super) fn sheprd_announcement(
        &self,
        leading: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let message = Announcements::current(cx)?;
        Some(self.announcement_strip(&message, leading, cx))
    }

    fn announcement_strip(
        &self,
        message: &Message,
        leading: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let (slot, glyph) = look(message.level);
        let color = theme.ink(theme.palette[slot]);
        let level = match message.level {
            Level::Info => fl!("window-sheprd-announcement-info"),
            Level::Warning => fl!("window-sheprd-announcement-warning"),
            Level::Critical => fl!("window-sheprd-announcement-critical"),
        };
        let expanded = Announcements::expanded(&message.id, cx);
        let closing = message.clone();
        let toggled = message.id.clone();
        div()
            .id("sheprd-announcement")
            .debug_selector(|| "sheprd-announcement".into())
            .role(Role::Banner)
            .aria_label(level)
            .flex_none()
            .w_full()
            .flex()
            .when(expanded, |strip| strip.items_start())
            .when(!expanded, |strip| strip.items_center())
            .gap(px(10.))
            .pl(px(leading))
            .pr(px(8.))
            .py(px(7.))
            .bg(rgb(crate::config::mix(theme.background, color, 14)))
            .border_b_1()
            .border_color(rgb(color))
            .border_l(px(3.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .size(px(18.))
                    .rounded_full()
                    .bg(rgb(color))
                    .text_color(rgb(theme.background))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(11.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph),
            )
            .child(
                // Clicking the text shows all of it, or one line again.
                div()
                    .id("sheprd-announcement-text")
                    .debug_selector(|| "sheprd-announcement-text".into())
                    .role(Role::Button)
                    .aria_expanded(expanded)
                    .aria_label(if expanded {
                        fl!("window-sheprd-announcement-collapse")
                    } else {
                        fl!("window-sheprd-announcement-expand")
                    })
                    .map(|control| self.chrome_stop(Region::TitleBar, control))
                    .min_w_0()
                    .flex_1()
                    .cursor_pointer()
                    .rounded(px(crate::config::corners::CONTROL))
                    .child(announcement_text(
                        message,
                        expanded,
                        theme.muted,
                        &self.announcement_scroll,
                    ))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        Announcements::toggle_expanded(&toggled, cx);
                    })
                    // The arrows, Page Up and Down, Home, and End scroll the
                    // expanded text, so the keyboard can read all of it.
                    .when(expanded, |text| {
                        let scroll = self.announcement_scroll.clone();
                        text.on_key_down(move |event: &KeyDownEvent, window, cx| {
                            if event.keystroke.modifiers != Modifiers::default() {
                                return;
                            }
                            let offset = scroll.offset();
                            let max = scroll.max_offset().y;
                            if let Some(y) = scrolled(&event.keystroke.key, offset.y, max) {
                                scroll.set_offset(point(offset.x, y));
                                cx.stop_propagation();
                                window.refresh();
                            }
                        })
                    }),
            )
            .children(message.link.as_ref().map(|link| {
                let url = link.url.clone();
                div()
                    .id("sheprd-announcement-link")
                    .debug_selector(|| "sheprd-announcement-link".into())
                    .role(Role::Link)
                    .map(|control| self.chrome_stop(Region::TitleBar, control))
                    .min_w_0()
                    .max_w(px(LINK_MAX_WIDTH))
                    .truncate()
                    .px(px(6.))
                    .rounded(px(crate::config::corners::CONTROL))
                    .cursor_pointer()
                    .text_color(rgb(color))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.bg(rgb(theme.active)))
                    .child(format!("{} →", safe_text(&link.label, MAX_LABEL)))
                    .on_click(move |_, _, cx| {
                        // Checked when parsed; checked again where it leaves the app.
                        if sheprd_announcements::allowed_link(&url) {
                            cx.open_url(&url);
                        }
                    })
            }))
            .child(
                div()
                    .id("sheprd-announcement-dismiss")
                    .debug_selector(|| "sheprd-announcement-dismiss".into())
                    .role(Role::Button)
                    .aria_label(fl!("window-dismiss"))
                    .map(|control| self.chrome_stop(Region::TitleBar, control))
                    .flex_none()
                    .size(px(24.))
                    .rounded(px(crate::config::corners::CONTROL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/close.svg")
                            .size(px(12.))
                            .text_color(rgb(theme.foreground)),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        Announcements::dismiss(&closing, cx);
                    })),
            )
            .into_any_element()
    }
}

/// The title and body: on one line, each shrinking and truncated so Close
/// stays in a narrow window, or all of them wrapped, line breaks kept.
fn announcement_text(
    message: &Message,
    expanded: bool,
    muted: u32,
    scroll: &ScrollHandle,
) -> AnyElement {
    let title = div()
        .debug_selector(|| "sheprd-announcement-title".into())
        .font_weight(FontWeight::SEMIBOLD)
        .child(safe_text(&message.title, MAX_TITLE));
    let body = div()
        .debug_selector(|| "sheprd-announcement-body".into())
        .text_color(rgb(muted));
    if expanded {
        let lines = message
            .body
            .split('\n')
            .map(|line| div().min_h(px(8.)).child(safe_text(line, MAX_BODY)));
        return div()
            .id("sheprd-announcement-scroll")
            .debug_selector(|| "sheprd-announcement-scroll".into())
            .max_h(px(EXPANDED_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .gap(px(2.))
            .whitespace_normal()
            .child(title)
            .when(!message.body.is_empty(), |text| {
                text.child(body.flex().flex_col().children(lines))
            })
            .into_any_element();
    }
    let line = safe_text(&message.body.replace('\n', " "), MAX_BODY);
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .min_w_0()
        .child(title.min_w_0().truncate())
        .when(!line.is_empty(), |text| {
            text.child(body.min_w_0().flex_1().truncate().child(line))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{EXPANDED_MAX_HEIGHT, LINE_STEP, scrolled};
    use gpui::px;

    #[test]
    fn keys_scroll_the_expanded_text_within_its_range() {
        let max = px(300.);
        assert_eq!(scrolled("down", px(0.), max), Some(px(-LINE_STEP)));
        assert_eq!(scrolled("up", px(0.), max), Some(px(0.)));
        assert_eq!(
            scrolled("pagedown", px(0.), max),
            Some(px(LINE_STEP - EXPANDED_MAX_HEIGHT))
        );
        assert_eq!(scrolled("pagedown", px(-290.), max), Some(-max));
        assert_eq!(scrolled("end", px(0.), max), Some(-max));
        assert_eq!(scrolled("home", -max, max), Some(px(0.)));
        assert_eq!(scrolled("a", px(0.), max), None);
    }
}
