//! What agents say they ran, on any computer. The page says whose words these
//! are, as nothing here was checked.

use super::{
    agent_log_setup::Place,
    sheets::Field,
    shell::{AppView, Page, empty},
    theme::{CARD_RADIUS, MONO, Palette},
    widgets::{Weight, button, icon, icon_button, segments, tip},
};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, FontWeight, Hsla, IntoElement, Pixels,
    Role, SharedString, Stateful, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    button::Button,
    input::Input,
    menu::{DropdownMenu as _, PopupMenuItem},
};
use sheprd_machine_broker_client::protocol::LogLevel;
use sheprd_vm_menubar::{
    agent_log::{self, Filter, Group, Row, Shown, Status, View},
    controller::MenuController,
};

/// How many entries show at first, and with each press of "Show more".
const STEP: usize = 200;
/// How much further back each press of "Look further back" reads.
const FURTHER: usize = 4;
const LEVELS: [(Option<LogLevel>, &str); 3] = [
    (None, "All"),
    (Some(LogLevel::Change), "Changes"),
    (Some(LogLevel::Destructive), "Destructive"),
];

/// What the person chose on the page.
pub(crate) struct LogPage {
    pub(crate) filter: Filter,
    pub(crate) by_task: bool,
    /// The entry whose details show.
    pub(crate) selected: Option<i64>,
    limit: usize,
    /// How many of the newest entries to read.
    pub(crate) reach: usize,
    search: Option<Field>,
}

impl Default for LogPage {
    fn default() -> Self {
        Self {
            filter: Filter::default(),
            by_task: false,
            selected: None,
            limit: STEP,
            reach: View::default().reach,
            search: None,
        }
    }
}

/// Which names a menu lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    Agents,
    Hosts,
}

impl AppView {
    /// Picks up what agents logged while the page shows it.
    pub(super) fn follow_log(&mut self, controller: &MenuController, cx: &mut Context<Self>) {
        // Settings and the panel are windows of their own beside this one.
        if matches!(self.page, Page::Settings(_) | Page::Panel) {
            return;
        }
        let shows = self.page == Page::AgentLog;
        controller.watch_log(shows.then_some(View {
            level: self.log.filter.level,
            reach: self.log.reach,
        }));
        if !shows {
            return;
        }
        let read = controller.agent_log();
        let changed = read != self.data.agent_log;
        // Kept even when it says the same, so the next look compares pointers.
        self.data.agent_log = read;
        if changed {
            cx.notify();
        }
    }

    /// Makes the search field, which needs a window.
    pub(super) fn ready_log_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.log.search.is_none() {
            let field = Self::field_with(self.log.filter.search.clone(), window, cx);
            field.input.update(cx, |input, cx| {
                input.set_placeholder("Search agent log", window, cx);
            });
            self.log.search = Some(field);
        }
        // The field redraws the page on every change.
        if let Some(field) = &self.log.search {
            let typed = field.input.read(cx).value();
            if self.log.filter.search != typed.as_ref() {
                self.log.filter.search = typed.to_string();
            }
        }
    }

    /// Whether agents have logged nothing at all yet.
    fn log_is_new(&self) -> bool {
        !self.log.filter.is_on()
            && self.data.agent_log.as_ref().is_some_and(|shown| {
                shown.log.entries.is_empty()
                    && shown.log.problem.is_none()
                    && shown.trouble.is_none()
            })
    }

    /// What goes beside the title.
    pub(super) fn log_header(&self, colors: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.data.agent_log.as_ref();
        // Nobody can be set up while nothing is logged.
        if self.log_is_new() || shown.is_none_or(|shown| shown.log.problem.is_some()) {
            return Vec::new();
        }
        let view = cx.entity().downgrade();
        vec![
            button(
                "log-setup",
                Some("icons/plus.svg"),
                "Set up an agent",
                Weight::Plain,
                true,
                colors,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.ask_log_setup(Place::Here, window, cx);
            }))
            .into_any_element(),
            segments(
                "log-order",
                &[(false, "By time"), (true, "By task")],
                self.log.by_task,
                colors,
                move |by_task, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.log.by_task = by_task;
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
        ]
    }

    pub(super) fn agent_log_page(&self, colors: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let page = div()
            .child(
                div()
                    .pb(px(12.))
                    .text_color(colors.sub)
                    .child("What agents say they ran, on any computer. Sheprd VM does not run or check these commands."),
            )
            .children(self.log_trouble(colors, cx));
        let Some(shown) = &self.data.agent_log else {
            return page
                .child(empty(
                    if self.data.snapshot.connected {
                        "Reading the agent log…"
                    } else {
                        "Not connected"
                    },
                    colors,
                ))
                .into_any_element();
        };
        if let Some(problem) = &shown.log.problem {
            return page
                .child(empty(format!("Nothing is logged now. {problem}."), colors))
                .into_any_element();
        }
        let page = page.children(shown.trouble.as_ref().map(|trouble| {
            div().pb(px(12.)).text_color(colors.danger).child(format!(
                "Cannot read the agent log: {trouble}. Trying again."
            ))
        }));
        if shown.trouble.is_some() && shown.log.entries.is_empty() {
            return page.into_any_element();
        }
        if self.log_is_new() {
            return page.child(self.log_welcome(colors, cx)).into_any_element();
        }
        let now = self.data.now_ms;
        let (rows, more) = agent_log::rows(&shown.log, &self.log.filter, self.log.limit, now);
        let list = if rows.is_empty() {
            empty("Nothing in the log matches.", colors).into_any_element()
        } else if self.log.by_task {
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .children(
                    agent_log::groups(rows)
                        .iter()
                        .map(|group| self.log_group(group, colors, cx)),
                )
                .into_any_element()
        } else {
            self.log_table(&rows, colors, cx).into_any_element()
        };
        let details = self
            .log
            .selected
            .and_then(|id| agent_log::row(&shown.log, id, now))
            .map(|row| self.log_details(&row, colors, cx));
        page.child(self.log_filters(colors, cx))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(list)
                            .when(more > 0, |list| {
                                list.child(
                                    div().flex().justify_center().pt(px(12.)).child(
                                        button(
                                            "log-more",
                                            None,
                                            format!("Show more ({more})"),
                                            Weight::Plain,
                                            true,
                                            colors,
                                        )
                                        .on_click(
                                            cx.listener(|view, _: &ClickEvent, _, cx| {
                                                view.log.limit += STEP;
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                                )
                            })
                            .when(more == 0 && shown.log.truncated, |list| {
                                list.child(self.log_cutoff(shown, colors, cx))
                            }),
                    )
                    .children(details),
            )
            .into_any_element()
    }

    /// Says that older entries were not read, so that a search which finds
    /// nothing is not taken for an answer about all of them.
    fn log_cutoff(&self, shown: &Shown, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let looking = self.log.reach > shown.reach;
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .pt(px(12.))
            .text_color(colors.sub)
            .child(format!(
                "Only the newest {} entries were read. There are older ones.",
                shown.log.entries.len()
            ))
            .child(
                button(
                    "log-further",
                    None,
                    if looking {
                        "Looking…"
                    } else {
                        "Look further back"
                    },
                    Weight::Plain,
                    !looking,
                    colors,
                )
                .when(!looking, |button| {
                    button.on_click(
                        cx.listener(|view, _: &ClickEvent, _, cx| view.look_further_back(cx)),
                    )
                }),
            )
    }

    pub(super) fn look_further_back(&mut self, cx: &mut Context<Self>) {
        self.log.reach = self.log.reach.saturating_mul(FURTHER);
        cx.notify();
    }

    fn log_filters(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let view = cx.entity().downgrade();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .pb(px(12.))
            .child(segments(
                "log-level",
                &LEVELS,
                self.log.filter.level,
                colors,
                move |level, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.log.filter.level = level;
                        view.log.limit = STEP;
                        view.log.reach = View::default().reach;
                        cx.notify();
                    });
                },
            ))
            .child(self.log_menu(Names::Agents, cx))
            .child(self.log_menu(Names::Hosts, cx))
            .child(div().flex_1())
            .children(self.log.search.as_ref().map(|field| {
                div().flex_none().w(px(190.)).child(
                    Input::new(&field.input)
                        .cleanable(true)
                        .prefix(icon("icons/search.svg", colors.faint).size(px(13.)))
                        .aria_label("Search agent log"),
                )
            }))
    }

    /// A menu that narrows the list to one agent or one host.
    fn log_menu(&self, names: Names, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let filter = &self.log.filter;
        let (id, everything, chosen) = match names {
            Names::Agents => ("log-agents", "All agents", filter.agent.clone()),
            Names::Hosts => ("log-hosts", "All hosts", filter.host.clone()),
        };
        let view = cx.entity().downgrade();
        Button::new(id)
            .outline()
            .label(chosen.unwrap_or_else(|| everything.to_owned()))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, cx| {
                // Read as it opens, so the menu lists who has logged by then.
                let Some((listed, chosen)) = view.upgrade().map(|view| {
                    let view = view.read(cx);
                    let log = view.data.agent_log.as_ref().map(|shown| &shown.log);
                    match names {
                        Names::Agents => (
                            log.map(agent_log::agents).unwrap_or_default(),
                            view.log.filter.agent.clone(),
                        ),
                        Names::Hosts => (
                            log.map(agent_log::hosts).unwrap_or_default(),
                            view.log.filter.host.clone(),
                        ),
                    }
                }) else {
                    return menu;
                };
                let choices = std::iter::once(None).chain(listed.into_iter().map(Some));
                for choice in choices {
                    let view = view.clone();
                    let label = choice.clone().unwrap_or_else(|| everything.to_owned());
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(choice == chosen)
                            .on_click(move |_, _, cx| {
                                let choice = choice.clone();
                                let _ = view.update(cx, |view, cx| {
                                    match names {
                                        Names::Agents => view.log.filter.agent = choice,
                                        Names::Hosts => view.log.filter.host = choice,
                                    }
                                    view.log.limit = STEP;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu.scrollable(true)
            })
    }

    /// Room for `17:05`, or for `5:05 PM`.
    fn time_width(&self) -> Pixels {
        px(if self.clock.twelve_hour { 58. } else { 40. })
    }

    fn log_table(&self, rows: &[Row], colors: &Palette, cx: &mut Context<Self>) -> Div {
        let mut lines: Vec<AnyElement> = vec![
            line(colors)
                .py(px(7.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.faint)
                .child(div().flex_none().w(self.time_width()).child("Time"))
                .child(div().flex_none().w(SENDER).child("Sent by"))
                .child(div().flex_none().w(HOST).child("Ran on"))
                .child(div().flex_1().min_w_0().child("Command"))
                .child(div().flex_none().w(OUTCOME).child("Agent reported"))
                .into_any_element(),
        ];
        let now = self.data.now_ms;
        let mut day = self.clock.day_start(now);
        for row in rows {
            let its_day = self.clock.day_start(row.at_ms);
            if its_day != day {
                day = its_day;
                lines.push(
                    line(colors)
                        .py(px(5.))
                        .bg(colors.side)
                        .text_size(px(12.))
                        .text_color(colors.sub)
                        .child(self.clock.day(row.at_ms, now))
                        .into_any_element(),
                );
            }
            lines.push(
                self.log_row(row, true, self.clock.time(row.at_ms), colors, cx)
                    .into_any_element(),
            );
        }
        card(colors).overflow_hidden().children(lines)
    }

    fn log_row(
        &self,
        row: &Row,
        sender: bool,
        time: String,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = row.id;
        let on = self.log.selected == Some(id);
        let destructive = row.is_destructive();
        let (hover, ring) = (colors.hover, colors.agent);
        let host = row.ran_on.clone().unwrap_or_default();
        let told = [
            Some(if destructive {
                format!("Destructive: {}", row.line())
            } else {
                row.line()
            }),
            Some(format!("sent by {}", row.who.described())),
            row.ran_on.as_ref().map(|host| format!("on {host}")),
            row.outcome(),
        ];
        let told = told.into_iter().flatten().collect::<Vec<_>>().join(", ");
        line(colors)
            .id(SharedString::from(format!("log-{id}")))
            .role(Role::Button)
            .aria_label(told)
            .aria_selected(on)
            .tab_index(0)
            .relative()
            .h(px(33.))
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(ring))
            .when(on, |line| line.bg(colors.selected))
            .when(!on, |line| line.hover(move |style| style.bg(hover)))
            .when(destructive, |line| {
                line.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(px(3.))
                        .bg(colors.danger),
                )
            })
            .child(
                div()
                    .flex_none()
                    .min_w(self.time_width())
                    .text_size(px(12.))
                    .text_color(colors.faint)
                    .child(time),
            )
            .when(sender, |line| {
                line.child(
                    div()
                        .id(SharedString::from(format!("log-sender-{id}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(7.))
                        .w(SENDER)
                        .text_size(px(12.))
                        .tooltip(tip(row.who.described()))
                        .child(icon(row.who.icon, colors.agent).size(px(13.)))
                        .child(div().min_w_0().truncate().child(row.sender().to_owned())),
                )
            })
            .child(
                div()
                    .flex_none()
                    .w(HOST)
                    .truncate()
                    .text_size(px(12.))
                    .child(host),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .map(|words| match (&row.command, destructive) {
                        (None, _) => words.text_color(colors.sub),
                        (Some(_), true) => mono(words)
                            .text_color(colors.danger)
                            .font_weight(FontWeight::SEMIBOLD),
                        (Some(_), false) => mono(words),
                    })
                    .child(row.line()),
            )
            .child(div().flex_none().w(OUTCOME).children(outcome(row, colors)))
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.log.selected = (view.log.selected != Some(id)).then_some(id);
                cx.notify();
            }))
    }

    fn log_group(&self, group: &Group, colors: &Palette, cx: &mut Context<Self>) -> Div {
        card(colors)
            .overflow_hidden()
            .child(
                line(colors)
                    .py(px(8.))
                    .gap(px(10.))
                    .child(icon(group.icon, colors.agent).size(px(17.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(group.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(colors.sub)
                                    .child(group.detail.clone()),
                            ),
                    )
                    .when(group.destructive > 0, |line| {
                        line.child(tag(format!("{} destructive", group.destructive), colors))
                    }),
            )
            .children(group.rows.iter().map(|row| {
                let time = self.clock.moment(row.at_ms, self.data.now_ms);
                self.log_row(row, false, time, colors, cx)
            }))
    }

    /// Everything the agent said about one entry.
    fn log_details(&self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let who = row.who.name.clone();
        let now = self.data.now_ms;
        let facts = [
            ("Task", row.task.clone(), false),
            (
                "Project",
                row.who.place.as_ref().map(|place| place.label()),
                false,
            ),
            ("Ran on", row.ran_on.clone(), false),
            ("Sent from", row.sent_from.clone(), false),
            ("Folder", row.folder.clone(), true),
            ("Logged", Some(row.logged(&self.clock, now)), false),
            ("Finished", row.finished(&self.clock, now), false),
        ];
        card(colors)
            .flex_none()
            .w(px(300.))
            .px(px(16.))
            .py(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pb(px(12.))
                    .child(icon(row.who.icon, colors.agent).size(px(18.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("Sent by {who}")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.sub)
                                    .child("Not checked by Sheprd VM"),
                            ),
                    )
                    .child(
                        icon_button(
                            "log-close",
                            "icons/close.svg",
                            "Close details",
                            Weight::Plain,
                            colors,
                        )
                        .on_click(cx.listener(
                            |view, _: &ClickEvent, _, cx| {
                                view.log.selected = None;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .pb(px(8.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.message.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pb(px(10.))
                    .when(row.is_destructive(), |line| {
                        line.child(tag("Destructive", colors))
                    })
                    .children(outcome(row, colors)),
            )
            .children(row.command.clone().map(|command| {
                let copied = command.clone();
                div()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .p(px(9.))
                    .mb(px(8.))
                    .rounded(super::theme::RADIUS)
                    .bg(colors.side)
                    .child(mono(div()).flex_1().min_w_0().child(command))
                    .child(
                        icon_button(
                            "log-copy",
                            "icons/copy.svg",
                            "Copy command",
                            Weight::Plain,
                            colors,
                        )
                        .on_click(cx.listener(
                            move |view, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                                view.say("Copied the command", false, cx);
                            },
                        )),
                    )
            }))
            .children(facts.into_iter().filter_map(|(name, value, code)| {
                let value = div().flex_1().min_w_0().child(value?);
                Some(
                    div()
                        .flex()
                        .py(px(7.))
                        .border_b_1()
                        .border_color(colors.line)
                        .child(
                            div()
                                .flex_none()
                                .w(px(76.))
                                .text_color(colors.sub)
                                .child(name),
                        )
                        .child(if code { mono(value) } else { value }),
                )
            }))
            .children(row.said.clone().map(|said| {
                div()
                    .pt(px(14.))
                    .child(
                        div()
                            .pb(px(4.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{who} said")),
                    )
                    .child(div().text_color(colors.sub).child(format!("“{said}”")))
            }))
    }
}

const SENDER: Pixels = px(118.);
const HOST: Pixels = px(76.);
const OUTCOME: Pixels = px(130.);

fn card(colors: &Palette) -> Div {
    div()
        .rounded(CARD_RADIUS)
        .border_1()
        .border_color(colors.line)
        .bg(colors.card)
}

/// One line across a card.
fn line(colors: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .border_b_1()
        .border_color(colors.line)
}

fn mono(text: Div) -> Div {
    text.font_family(MONO).text_size(px(11.5))
}

fn tag(text: impl Into<SharedString>, colors: &Palette) -> Div {
    div()
        .flex_none()
        .px(px(7.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(colors.danger.opacity(0.11))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.danger)
        .child(text.into())
}

/// How the agent said it went. A failure is not red, which marks only what is
/// destructive.
fn outcome(row: &Row, colors: &Palette) -> Option<Div> {
    let dot = |fill: Option<Hsla>| {
        let dot = div().flex_none().size(px(8.)).rounded_full();
        match fill {
            Some(fill) => dot.bg(fill),
            None => dot.border_1().border_color(colors.faint),
        }
        .into_any_element()
    };
    let mark = |path, color| icon(path, color).size(px(13.)).into_any_element();
    let (ink, before) = match row.status {
        Status::Note => return None,
        Status::Running => (colors.agent, dot(Some(colors.agent))),
        Status::Done => (colors.sub, mark("icons/check.svg", colors.running)),
        Status::Failed { .. } => (colors.ink, mark("icons/close.svg", colors.ink)),
        Status::NoResult => (colors.sub, dot(None)),
    };
    Some(
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(ink)
            .child(before)
            .child(div().min_w_0().truncate().child(row.outcome()?)),
    )
}

#[cfg(test)]
mod tests;
