//! A pull request's description in the rail: its first lines under the
//! branch's own pull request, a tab with all of it, and the drawing the tab
//! shares with the sheet over the chat (`viewer::description`). Everything
//! here is drawn from memory (`crate::chat::pr_descriptions`).

use super::{super::gif::Gif, verdict::Verdict, verdict::detail};
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        pr_descriptions::{Cell, Descriptions, Page, Part, Picture, Shot},
        rail_pulls,
        rail_tabs::Front,
        rich::Block,
        selection::{Document, Region, Selection},
        view::{
            layout::Voice,
            rich::links,
            selection::{Geometry, Scope},
        },
    },
    config::corners,
    fonts::StyledFont,
    github::Server,
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::EntryId;

/// The rail's own padding at each side.
const PADDING: f32 = 12.;
/// Space around a picture in a table's cell.
const CELL: f32 = 10.;
/// The tallest a picture is drawn, so a phone's does not fill the sheet.
const MAX_HEIGHT: f32 = 620.;
/// The room a picture of unknown size takes until it comes.
const UNKNOWN: f32 = 120.;

/// The size `shot` is drawn at in `room`: its own, or the width its HTML
/// asks for, made to fit.
fn fit(shot: &Shot, (width, height): (f32, f32), room: f32) -> (f32, f32) {
    let wanted = shot.width.unwrap_or(width).min(room);
    let scale = (wanted / width).min(MAX_HEIGHT / height);
    (width * scale, height * scale)
}

impl SheprdWindow {
    /// How much of a pane of `bounds` the rail takes beside the chat.
    pub(in crate::chat::view) fn chat_rail_beside(
        &self,
        chat: &ChatPane,
        bounds: Bounds<Pixels>,
    ) -> Pixels {
        if self.chat_rail_shows(chat, bounds) {
            self.chat_rail_room(bounds)
        } else {
            px(0.)
        }
    }

    /// The first lines of the description under the branch's own pull
    /// request, and the way to the rest.
    pub(super) fn render_rail_description_lead(
        &self,
        chat: &ChatPane,
        url: &str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = &self.theme;
        let lead = Descriptions::kept(url, cx)?.lead.clone()?;
        let pane = chat.target.pane_id.clone();
        let url = url.to_owned();
        Some(
            div()
                .id("chat-rail-description")
                .debug_selector(|| "chat-rail-description".into())
                .flex()
                .flex_col()
                .gap(px(2.))
                .cursor_pointer()
                .text_size(self.chat_small_text())
                .child(
                    div()
                        .line_clamp(3)
                        .text_ellipsis()
                        .text_color(rgb(theme.subtext()))
                        .child(lead),
                )
                .child(
                    div()
                        .text_color(rgb(theme.primary()))
                        .child(fl!("chat-rail-pr-read-more")),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_pr_description(&pane, &url, window, cx);
                })),
        )
    }

    /// The tab of the branch's own pull request, when it has one.
    pub(super) fn render_rail_description_chip(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let pull = self.chat_own_pull_request(chat)?;
        let pane = chat.target.pane_id.clone();
        let front = chat.rail_state.tabs.front == Front::PullRequest;
        let name = fl!("chat-rail-pr-tab", number = pull.number.to_string());
        // Behind the Context, whose own button takes room, the number alone
        // keeps **+** in reach at the rail's usual width.
        let label = if front {
            name.clone()
        } else {
            format!("#{}", pull.number)
        };
        Some(
            self.rail_tab_chip("chat-rail-tab-pull-request", front, cx)
                .role(Role::Button)
                .aria_label(name)
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(chat) = this.chats.pane_mut(&pane) {
                        chat.rail_state.tabs.front = Front::PullRequest;
                    }
                    if let Some(url) = this
                        .chats
                        .pane(&pane)
                        .and_then(|chat| this.chat_own_pull_request(chat))
                        .map(|pull| pull.url)
                    {
                        Descriptions::page(&url, cx);
                        this.prepare_pr_pages(cx);
                    }
                    cx.notify();
                })),
        )
    }

    /// The tab's body: the title, where it stands, and the description, in
    /// one column. `None` without a pull request, as the Context then shows.
    pub(super) fn render_rail_description(
        &self,
        chat: &ChatPane,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pull = self.chat_own_pull_request(chat)?;
        let title = self
            .rail_pull_request(&pull.url)
            .map(|pr| safe_text(&pr.title, 300));
        Some(
            div()
                .debug_selector(|| "chat-rail-pull-request-tab".into())
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(title.map(|title| {
                    div()
                        .text_size(px(self.chat_text_size() * 1.1))
                        .font_weight(FontWeight::BOLD)
                        .child(title)
                }))
                .children(self.render_description_facts(&pull.url, true))
                .child(
                    self.render_description(
                        &chat.target.pane_id,
                        &pull.url,
                        f32::from(width) - 2. * PADDING - 1.,
                        true,
                        cx,
                    )
                    .pt(px(8.)),
                )
                .into_any_element(),
        )
    }

    /// What stays under the tab's body: the sheet, and the browser.
    pub(super) fn render_rail_description_footer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if chat.rail_state.tabs.front != Front::PullRequest {
            return None;
        }
        let theme = &self.theme;
        let url = self.chat_own_pull_request(chat)?.url;
        let page =
            self.description_page_button("chat-rail-pr-open", fl!("chat-rail-pr-github"), &url);
        let pane = chat.target.pane_id.clone();
        let expand = self
            .viewer_icon_button(
                "chat-rail-pr-expand",
                "icons/expand.svg",
                fl!("chat-rail-pr-expand"),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_pr_description(&pane, &url, window, cx);
            }));
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .px(px(PADDING))
                .py(px(8.))
                .border_t_1()
                .border_color(rgb(theme.active))
                .child(expand)
                .child(page),
        )
    }

    /// Where the pull request stands, its branches, and its size, from the
    /// status the app already follows. `narrow` names its number here, which
    /// the sheet has in its title.
    pub(in crate::chat::view) fn render_description_facts(
        &self,
        url: &str,
        narrow: bool,
    ) -> Option<Div> {
        let pr = self.rail_pull_request(url)?;
        let theme = &self.theme;
        let small = self.chat_small_text();
        let reviewers = self.reviewers_for(&pr.url);
        let verdict = Verdict::of(&pr, &reviewers);
        let color = crate::pull_request::color(&pr, theme);
        let branch = |name: String| {
            div()
                .min_w_0()
                .truncate()
                .px(px(5.))
                .rounded(px(corners::SMALL))
                .bg(rgb(theme.palette[4]).opacity(0.12))
                .text_font(&self.config.terminal)
                .text_size(small)
                .text_color(rgb(theme.ink(theme.palette[4])))
                .child(name)
        };
        let status = if narrow {
            super::chat_rail_badge(
                format!("#{} · {}", pr.number, verdict.headline()),
                rgb(color),
                small,
            )
        } else {
            let ink = theme.text_on(color);
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .py(px(2.))
                .rounded_full()
                .bg(rgb(color))
                .text_color(rgb(ink))
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::icons::icon("icons/pull-request.svg", 11., ink))
                .child(verdict.headline())
        };
        let branches = (!pr.base_ref_name.is_empty() && !pr.head_ref_name.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(5.))
                .child(branch(safe_text(&pr.base_ref_name, 80)))
                .child(crate::icons::icon("icons/arrow-left.svg", 10., theme.muted))
                .child(
                    branch(safe_text(&pr.head_ref_name, 120))
                        .debug_selector(|| "chat-pr-head-branch".into()),
                )
        });
        let sizes = pr.has_details().then(|| {
            div()
                .flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_color(rgb(theme.ink(theme.palette[2])))
                        .child(format!("+{}", crate::sidebar::compact(pr.additions))),
                )
                .child(
                    div()
                        .text_color(rgb(theme.ink(theme.palette[1])))
                        .child(format!("-{}", crate::sidebar::compact(pr.deletions))),
                )
                .when(pr.changed_files > 0, |sizes| {
                    sizes.child(fl!("chat-rail-pr-files", count = pr.changed_files))
                })
        });
        Some(
            div()
                .debug_selector(|| "chat-pr-facts".into())
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(10.))
                .gap_y(px(4.))
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .child(status)
                .children(branches)
                .children(sizes)
                .children(detail(&pr, verdict, &reviewers)),
        )
    }

    /// The description of `url` in `room` points, from memory. `narrow`
    /// stacks what a wide one sets side by side.
    pub(in crate::chat::view) fn render_description(
        &self,
        pane_id: &str,
        url: &str,
        room: f32,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let note = |name: &'static str, text: String| {
            div()
                .debug_selector(move || name.into())
                .py(px(16.))
                .text_size(self.chat_small_text())
                .text_color(rgb(self.theme.muted))
                .child(text)
        };
        let Some(page) = Descriptions::laid_out(url, cx) else {
            let signed_in = rail_pulls::parts(url).is_some_and(|(owner, ..)| {
                self.pr_tokens()
                    .is_some_and(|tokens| tokens.reader(&Server::GitHub, &owner).is_some())
            });
            return note(
                "chat-pr-waiting",
                if signed_in {
                    fl!("chat-rail-pr-waiting")
                } else {
                    fl!("chat-rail-pr-signed-out")
                },
            );
        };
        if page.parts.is_empty() {
            return note("chat-pr-empty", fl!("chat-rail-pr-empty"));
        }
        // Nothing here joins the chat's own text selection.
        let document = Document::default();
        let selection = Selection::default();
        let geometry = Geometry::default();
        let scope = Scope::new(
            pane_id,
            EntryId(u64::MAX),
            Region::Body(0),
            &document,
            &selection,
            &geometry,
        );
        let size = if narrow {
            f32::from(self.chat_small_text())
        } else {
            self.chat_text_size()
        };
        let voice = Voice::page(size);
        let parts: Vec<AnyElement> = page
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let part = match part {
                    Part::Rich(blocks) => self.render_chat_rich(
                        (pane_id, links::Mode::Configured),
                        blocks,
                        &page.visuals.borrow(),
                        &scope,
                        voice,
                        cx,
                    ),
                    Part::Grid { head, rows } => {
                        let voice = Voice::page(f32::from(self.chat_small_text()));
                        let mut words = |blocks: &[Block]| {
                            self.render_chat_rich(
                                (pane_id, links::Mode::Configured),
                                blocks,
                                &page.visuals.borrow(),
                                &scope,
                                voice,
                                cx,
                            )
                        };
                        self.render_description_grid(&page, head, rows, (room, narrow), &mut words)
                    }
                };
                // Blocks are numbered within their part.
                div()
                    .id(("chat-pr-part", index))
                    .min_w_0()
                    .child(part)
                    .into_any_element()
            })
            .collect();
        div()
            .debug_selector(|| "chat-pr-description".into())
            .flex()
            .flex_col()
            .gap(px(size * 1.2))
            .children(parts)
    }

    /// Pictures side by side under their titles, or one under the other,
    /// each with its own title, when narrow. `say` draws a cell's words.
    fn render_description_grid(
        &self,
        page: &Page,
        head: &[String],
        rows: &[Vec<Cell>],
        (room, narrow): (f32, bool),
        say: &mut dyn FnMut(&[Block]) -> Div,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        // Blocks are numbered within their cell.
        let mut cells = 0usize;
        let mut say = |cell: &Cell| {
            cells += 1;
            (!cell.words.is_empty()).then(|| {
                div()
                    .id(("chat-pr-cell", cells))
                    .min_w_0()
                    .child(say(&cell.words))
            })
        };
        let words = |text: &str| {
            let text = safe_text(text.trim(), 2_000);
            (!text.is_empty()).then(|| div().text_size(small).child(text))
        };
        let titled = head.iter().any(|title| !title.trim().is_empty());
        let columns = rows
            .iter()
            .map(Vec::len)
            .chain([head.len()])
            .max()
            .unwrap_or(1)
            .max(1);
        if narrow || columns == 1 {
            let cells = rows.iter().flat_map(|row| row.iter().enumerate());
            return div().flex().flex_col().gap(px(10.)).children(
                cells
                    .filter(|(_, cell)| !cell.shots.is_empty() || !cell.words.is_empty())
                    .map(|(column, cell)| {
                        let title = head.get(column).and_then(|title| words(title));
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .children(title.map(|title| title.text_color(rgb(theme.subtext()))))
                            .children(say(cell))
                            .children(
                                cell.shots
                                    .iter()
                                    .map(|shot| self.render_description_picture(page, shot, room)),
                            )
                    }),
            );
        }
        let width = room / columns as f32;
        let inside = if titled {
            width - 2. * CELL - 2.
        } else {
            width - CELL
        };
        let line = |row: Vec<Div>, last: bool| {
            div()
                .flex()
                .when(titled && !last, |row| {
                    row.border_b_1().border_color(rgb(theme.active))
                })
                .children(row)
        };
        let title_row = titled.then(|| {
            let cells = (0..columns).map(|column| {
                div()
                    .w(px(width))
                    .px(px(CELL))
                    .py(px(5.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(head.get(column).and_then(|title| words(title)))
            });
            line(cells.collect(), false).bg(rgb(theme.surface))
        });
        let last = rows.len().saturating_sub(1);
        let body = rows.iter().enumerate().map(|(index, row)| {
            let cells = row.iter().map(|cell| {
                div()
                    .w(px(width))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .when(titled, |cell| cell.p(px(CELL)))
                    .children(say(cell))
                    .children(
                        cell.shots
                            .iter()
                            .map(|shot| self.render_description_picture(page, shot, inside)),
                    )
            });
            line(cells.collect(), index == last)
        });
        div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(titled, |grid| {
                grid.rounded(px(corners::SMALL))
                    .border_1()
                    .border_color(rgb(theme.active))
            })
            .when(!titled, |grid| grid.gap(px(CELL)))
            .children(title_row)
            .children(body)
    }

    /// One picture, its room while it comes, or a link where it is not
    /// drawn. A click opens it in the browser.
    fn render_description_picture(&self, page: &Page, shot: &Shot, room: f32) -> AnyElement {
        let theme = &self.theme;
        let room = room.max(1.);
        let src = shot.src.clone();
        let id = SharedString::from(format!("chat-pr-picture-{}", shot.src));
        let label = Some(safe_text(shot.alt.trim(), 200)).filter(|alt| !alt.is_empty());
        let frame = |(width, height): (f32, f32)| {
            div()
                .id(id.clone())
                .debug_selector(|| "chat-pr-picture".into())
                .max_w_full()
                .w(px(width))
                .h(px(height))
                .rounded(px(corners::SMALL))
        };
        match page.picture(shot) {
            Picture::Ready(drawn) => {
                let size = fit(shot, (drawn.width, drawn.height), room);
                let corner = px(corners::SMALL);
                frame(size)
                    .cursor_pointer()
                    .aria_label(label.unwrap_or_else(|| fl!("chat-rail-pr-picture")))
                    .child(match Gif::new(&drawn.texture, size, corner, theme) {
                        Some(gif) => gif.into_any_element(),
                        None => img(drawn.texture.clone())
                            .size_full()
                            .rounded(corner)
                            .into_any_element(),
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(&src);
                    })
                    .into_any_element()
            }
            Picture::Waiting(saved) => {
                let size = saved.map_or((room, UNKNOWN), |saved| fit(shot, saved.size(), room));
                frame(size)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(theme.surface))
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.muted))
                    .child(fl!("chat-rail-pr-picture-loading"))
                    .into_any_element()
            }
            Picture::Link => div()
                .id(id)
                .debug_selector(|| "chat-pr-picture-link".into())
                .flex()
                .items_center()
                .gap(px(5.))
                .cursor_pointer()
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.primary()))
                .child(crate::icons::icon(
                    "icons/external.svg",
                    11.,
                    theme.primary(),
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(label.unwrap_or_else(|| fl!("chat-rail-pr-picture"))),
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    // The text is untrusted: only a web page is opened.
                    if let Ok(url) = crate::browser::WebUrl::from_typed(&src) {
                        cx.open_url(url.as_str());
                    }
                })
                .into_any_element(),
        }
    }
}
