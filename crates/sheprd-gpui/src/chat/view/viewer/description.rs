//! A pull request's description over its chat, the rail left in view. It is
//! drawn from what the app already holds (`crate::chat::pr_descriptions`),
//! so it opens within the click's own frame: no request, no disk, and no
//! animation to wait through.

use super::{Showing, Viewer};
use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, pr_descriptions::Descriptions},
    config::corners,
    i18n::fl,
    motion,
    notifications::safe_text,
    window::Flash,
};
use gpui::{prelude::*, *};

/// Space around the sheet.
const AROUND: f32 = 18.;
/// Space inside it, at the sides.
const INSIDE: f32 = 24.;
/// The widest sheet, in ems of its text, which runs across all of it: past
/// it, lines only grow harder to read.
const MAX_WIDTH: f32 = 70.;
/// Points an arrow key scrolls.
const LINE: f32 = 48.;

/// The description a viewer shows.
pub(super) struct Sheet {
    scroll: ScrollHandle,
    url: String,
}

impl Sheet {
    pub(super) fn url(&self) -> &str {
        &self.url
    }
}

impl SheprdWindow {
    /// Shows the description of the pull request at `url` over the chat in
    /// `pane_id`, at once: from memory, or saying it is not here yet.
    pub(in crate::chat) fn open_pr_description(
        &mut self,
        pane_id: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Descriptions::page(url, cx);
        self.prepare_pr_pages(cx);
        let sheet = Sheet {
            scroll: ScrollHandle::new(),
            url: url.to_owned(),
        };
        self.show_chat_viewer(pane_id, Showing::Description(Box::new(sheet)), window, cx);
    }

    /// The pull requests whose descriptions are open over a chat.
    pub(in crate::chat) fn open_pr_descriptions(&self) -> Vec<String> {
        self.chats
            .panes()
            .filter_map(|chat| match &chat.viewer.as_ref()?.showing {
                Showing::Description(sheet) => Some(sheet.url.clone()),
                Showing::Chat(_) | Showing::File(..) | Showing::Shared(_) => None,
            })
            .collect()
    }

    /// Handles a key while a description is open: the arrows and page keys
    /// scroll it, and the copy key copies its Markdown. Whether it was one.
    pub(super) fn description_sheet_key(
        &mut self,
        pane_id: &str,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Showing::Description(sheet)) = self
            .chats
            .pane(pane_id)
            .and_then(|chat| chat.viewer.as_ref())
            .filter(|viewer| !viewer.closing)
            .map(|viewer| &viewer.showing)
        else {
            return false;
        };
        let keystroke = &event.keystroke;
        if crate::actions::edit_modifiers(keystroke.modifiers) && keystroke.key == "c" {
            if let Some(kept) = Descriptions::kept(&sheet.url, cx) {
                let text = kept.body.to_string();
                crate::window::clipboard::write::write_item(ClipboardItem::new_string(text), cx);
                self.show_flash(Flash::success(fl!("chat-rail-pr-copied")), cx);
            }
            return true;
        }
        if keystroke.modifiers.modified() {
            return false;
        }
        let page = f32::from(sheet.scroll.bounds().size.height) * 0.9;
        let end = f32::from(sheet.scroll.max_offset().y);
        let now = -f32::from(sheet.scroll.offset().y);
        let to = match keystroke.key.as_str() {
            "down" => now + LINE,
            "up" => now - LINE,
            "pagedown" | "space" => now + page,
            "pageup" => now - page,
            "home" => 0.,
            "end" => end,
            _ => return false,
        };
        sheet
            .scroll
            .set_offset(point(px(0.), px(-to.clamp(0., end.max(0.)))));
        self.redraw_terminal(cx);
        cx.notify();
        true
    }

    pub(super) fn render_description_sheet(
        &self,
        chat: &ChatPane,
        viewer: &Viewer,
        sheet: &Sheet,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let rail = self.chat_rail_beside(chat, bounds);
        let room = (f32::from(bounds.size.width - rail) - 2. * AROUND)
            .clamp(1., self.chat_text_size() * MAX_WIDTH);
        let pull = self.rail_pull_request(&sheet.url);
        let number = pull.as_deref().map(|pr| format!("#{}", pr.number));
        let title = pull.as_deref().map_or_else(
            || {
                sheet
                    .url
                    .trim_start_matches("https://github.com/")
                    .to_owned()
            },
            |pr| safe_text(&pr.title, 300),
        );
        let close = {
            let pane = chat.target.pane_id.clone();
            let view = cx.entity().downgrade();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| this.close_chat_viewer(&pane, window, cx));
            }
        };
        let header = div()
            .flex_none()
            .px(px(INSIDE))
            .pt(px(16.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        div()
                            .debug_selector(|| "chat-pr-sheet-title".into())
                            .flex_1()
                            .min_w_0()
                            .text_size(px(self.chat_text_size() * 1.35))
                            .font_weight(FontWeight::BOLD)
                            .child(match number {
                                Some(number) => {
                                    let from = title.len() + 1;
                                    let text = format!("{title} {number}");
                                    let quiet = HighlightStyle {
                                        color: Some(rgb(theme.subtext()).into()),
                                        font_weight: Some(FontWeight::NORMAL),
                                        ..Default::default()
                                    };
                                    let range = from..text.len();
                                    StyledText::new(text).with_highlights([(range, quiet)])
                                }
                                None => StyledText::new(title),
                            }),
                    )
                    .child(
                        div()
                            .id("chat-pr-sheet-close")
                            .debug_selector(|| "chat-pr-sheet-close".into())
                            .role(Role::Button)
                            .aria_label(fl!("chat-rail-pr-close"))
                            .flex_none()
                            .p(px(5.))
                            .rounded(px(corners::SMALL))
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme.active)))
                            .child(crate::icons::icon("icons/close.svg", 13., theme.subtext()))
                            .on_click(close.clone()),
                    ),
            )
            .children(self.render_description_facts(&sheet.url, false));
        let body = div()
            .id("chat-pr-sheet-body")
            .debug_selector(|| "chat-pr-sheet-body".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&sheet.scroll)
            .px(px(INSIDE))
            .py(px(16.))
            .child(self.render_description(
                &chat.target.pane_id,
                &sheet.url,
                room - 2. * INSIDE - 2.,
                false,
                cx,
            ));
        let card = div()
            .id("chat-pr-sheet")
            .debug_selector(|| "chat-pr-sheet".into())
            .w(px(room))
            .max_h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .shadow_lg()
            .cursor_default()
            // Reading and pressing inside it never closes it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(header)
            .child(body)
            .child(self.render_description_footer(&sheet.url, cx));
        let closing = viewer.closing;
        let sheet = div()
            .id(SharedString::from(format!(
                "chat-viewer-{}",
                viewer.generation
            )))
            .debug_selector(|| "chat-viewer".into())
            .track_focus(viewer.focus())
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(rail)
            .occlude()
            .flex()
            .justify_center()
            .p(px(AROUND))
            .bg(rgba((theme.foreground << 8) | 0x38))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(close)
            .child(card);
        if !closing {
            return sheet.into_any_element();
        }
        sheet
            .with_animation(
                SharedString::from(format!("chat-viewer-{}-out", viewer.generation)),
                Animation::new(motion::duration(motion::LEAVE)),
                |sheet, k| sheet.opacity(if cfg!(test) { 0. } else { 1. - k }),
            )
            .into_any_element()
    }

    /// What the sheet ends with: how current the text is, and ways out.
    fn render_description_footer(&self, url: &str, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let kept = Descriptions::kept(url, cx).map(|kept| (kept.body.clone(), kept.read_at));
        let said = kept.as_ref().map(|(_, at)| {
            fl!(
                "chat-rail-pr-saved",
                ago = crate::automations::ago(*at, crate::automations::unix_now())
            )
        });
        let copy = kept.map(|(body, _)| {
            self.viewer_icon_button("chat-pr-copy", "icons/copy.svg", fl!("chat-rail-pr-copy"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    crate::window::clipboard::write::write_item(
                        ClipboardItem::new_string(body.to_string()),
                        cx,
                    );
                    this.show_flash(Flash::success(fl!("chat-rail-pr-copied")), cx);
                }))
        });
        div()
            .flex_none()
            .px(px(INSIDE))
            .py(px(9.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(theme.active))
            // The card clips square, so its last child rounds itself.
            .rounded_b(px(corners::PANEL))
            .bg(rgb(theme.surface))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.subtext()))
                    .children(said),
            )
            .children(copy)
            .child(self.description_page_button("chat-pr-open", fl!("chat-rail-pr-open"), url))
    }

    /// The button that opens the pull request's page in the browser.
    pub(in crate::chat::view) fn description_page_button(
        &self,
        name: &'static str,
        label: String,
        url: &str,
    ) -> Stateful<Div> {
        let url = url.to_owned();
        self.viewer_icon_button(name, "icons/external.svg", label)
            .role(Role::Button)
            .aria_label(fl!("chat-rail-pr-open"))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
    }
}
