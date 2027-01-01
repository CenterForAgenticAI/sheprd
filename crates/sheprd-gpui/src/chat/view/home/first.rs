//! Drawing the first screen of a new install ([`crate::chat::home::first`]).
//! The composer sits between two equal halves of the window, so what is
//! found later fills in below it without moving what is being typed.

mod pair;

use super::{super::agent_icon, icon};
use crate::{
    SheprdWindow,
    chat::home::first::{Choice, Menu, Screen, folders::Folder},
    config::{corners, mix},
    i18n::fl,
    menu::devices::discover::Known,
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::Agent;

const WIDTH: f32 = 720.;
/// Computers shown as cards; the rest are in the menu under the last one.
const CARDS: usize = 3;
/// Agents offered when none is installed.
const OFFERED: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Gemini];

/// A computer to run on, as its card and menu row show it.
enum Machine<'a> {
    Ours {
        id: &'a str,
        name: String,
        detail: String,
        online: bool,
        picked: bool,
    },
    /// Known, not added yet: picking it opens Add Device on it.
    Known(&'a Known),
}

/// A folder, drawn as no icon in the app is one.
pub(super) fn folder_mark(size: f32, color: u32) -> Div {
    let part = || div().absolute().left_0().bg(rgb(color));
    div()
        .flex_none()
        .relative()
        .w(px(size))
        .h(px(size * 0.8))
        .child(
            part()
                .top_0()
                .w(px(size * 0.48))
                .h(px(size * 0.4))
                .rounded(px(size * 0.11)),
        )
        .child(
            part()
                .top(px(size * 0.14))
                .w(px(size))
                .h(px(size * 0.66))
                .rounded(px(size * 0.13)),
        )
}

pub(super) fn shown_path(folder: &Folder) -> String {
    let home = sheprd_client::local_path::home_dir();
    safe_text(
        &crate::local_ports::home_relative(&folder.path, home.as_deref()),
        200,
    )
}

impl SheprdWindow {
    /// The first screen in the window's body. A host's layout has the body
    /// share the window, so there the overlay over all of it draws the screen
    /// (`Region::Overlay`) and the body stays blank.
    pub(crate) fn first_screen_body(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.hosted && self.first_screen_open() {
            return Some(div().flex_1().into_any_element());
        }
        self.render_first_screen(cx)
    }

    pub(crate) fn render_first_screen(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let screen = self.chats.home.screen.as_ref()?;
        let theme = &self.theme;
        let choice = self.first_choice(screen);
        let status = self.first_status();
        let heading = div()
            .flex_1()
            .min_h(px(60.))
            .flex()
            .flex_col()
            .justify_end()
            .pb(px(24.))
            .text_center()
            .text_size(px(self.config.ui.size + 13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(fl!("chat-home-title"));
        // Under the composer: room for everything above the page's last lines.
        let room = if matches!(choice, Choice::None(_)) {
            350.
        } else {
            290.
        };
        let below = div()
            .flex_1()
            .min_h(px(room))
            .relative()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(self.first_strip(screen, cx))
            .child(
                div()
                    .h(px(20.))
                    .text_center()
                    .children(match (&status, &screen.error) {
                        (Some(status), _) => Some(
                            div()
                                .debug_selector(|| "first-status".into())
                                .text_color(rgb(theme.primary()))
                                .child(status.clone()),
                        ),
                        (None, Some(error)) => Some(
                            div()
                                .debug_selector(|| "first-error".into())
                                .truncate()
                                .text_color(rgb(theme.ink(theme.palette[1])))
                                .child(safe_text(error, 300)),
                        ),
                        (None, None) => None,
                    }),
            )
            .child(self.first_computers(screen, cx))
            .when_some(
                match &choice {
                    Choice::None(installed) => Some(installed),
                    Choice::Looking | Choice::Agent(_) => None,
                },
                |column, installed| column.child(self.first_agent_rows(installed, cx)),
            )
            .children(screen.menu.map(|menu| self.first_menu(menu, screen, cx)));
        Some(
            div()
                .id("first-screen")
                .debug_selector(|| "first-screen".into())
                .relative()
                .flex_1()
                .size_full()
                .min_h_0()
                .overflow_y_scroll()
                .bg(rgb(theme.background))
                .text_color(rgb(theme.foreground))
                .text_size(px(self.config.ui.size))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.first_screen_key(event, window, cx);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    if let Some(screen) = &mut this.chats.home.screen
                        && screen.menu.take().is_some()
                    {
                        cx.notify();
                    }
                    if let Some(focus) = this.first_screen_focus(cx) {
                        window.focus(&focus, cx);
                    }
                }))
                .child(
                    // The window's height, or what the page needs, and then it
                    // scrolls: a heading, the composer, and what is below.
                    div()
                        .relative()
                        .w_full()
                        .h_full()
                        .min_h(px(60. + 110. + room))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .w_full()
                                .max_w(px(WIDTH + 48.))
                                .px(px(24.))
                                .flex()
                                .flex_col()
                                .child(heading)
                                .child(self.first_composer(screen, &choice, status.is_some(), cx))
                                .child(below),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom(px(18.))
                                .left_0()
                                .right_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(14.))
                                .child(self.first_phone(cx))
                                .child(
                                    div()
                                        .id("first-terminal")
                                        .debug_selector(|| "first-terminal".into())
                                        .cursor_pointer()
                                        .text_color(rgb(theme.muted))
                                        .hover(|link| link.text_color(rgb(theme.foreground)))
                                        .child(fl!("chat-first-terminal"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.leave_first_screen(window, cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn first_screen_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(screen) = &mut self.chats.home.screen else {
            return;
        };
        if screen.input.read(cx).is_composing() {
            return;
        }
        let key = &event.keystroke;
        match key.key.as_str() {
            "enter" if key.modifiers.shift => {
                screen.input.update(cx, |input, cx| input.paste("\n", cx));
            }
            "enter" if !event.is_held => self.send_first_prompt(window, cx),
            "escape" if screen.menu.take().is_some() => cx.notify(),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    fn first_composer(
        &self,
        screen: &Screen,
        choice: &Choice,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let line = mix(theme.background, theme.foreground, 11);
        let ready = !busy
            && !matches!(choice, Choice::None(_))
            && !screen.input.read(cx).text().trim().is_empty();
        let fill = if ready { theme.primary() } else { theme.active };
        let agent = match choice {
            Choice::Agent(agent) => Some(self.first_chip(
                "first-agent",
                icon(agent_icon(agent.display_name()), theme.foreground).into_any_element(),
                agent.display_name().to_owned(),
                screen.menu == Some(Menu::Agents),
                Menu::Agents,
                cx,
            )),
            Choice::Looking | Choice::None(_) => None,
        };
        div()
            .debug_selector(|| "first-composer".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .pb(px(10.))
            .rounded(px(14.))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(line))
            .child(div().min_h(px(44.)).child(screen.input.clone()))
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .children(agent)
                    .when(matches!(choice, Choice::Looking), |row| {
                        row.text_color(rgb(theme.muted))
                            .child(fl!("chat-first-looking-agent"))
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("first-send")
                            .debug_selector(|| "first-send".into())
                            .aria_label(fl!("chat-first-send"))
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(rgb(fill))
                            .when(ready, |button| button.cursor_pointer())
                            .child(icon(
                                "icons/arrow-up.svg",
                                if ready {
                                    theme.text_on(fill)
                                } else {
                                    theme.muted
                                },
                            ))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                if ready {
                                    this.send_first_prompt(window, cx);
                                }
                            })),
                    ),
            )
    }

    fn first_chip(
        &self,
        id: &'static str,
        mark: AnyElement,
        label: String,
        open: bool,
        menu: Menu,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .debug_selector(move || id.into())
            .h(px(28.))
            .min_w_0()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .when(open, |chip| chip.bg(rgb(theme.active)))
            .hover(|chip| chip.bg(rgb(theme.active)))
            .child(mark)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .child(icon("icons/chevron-down.svg", theme.muted).size(px(11.)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_first_menu(menu, cx);
            }))
    }

    fn first_strip(&self, screen: &Screen, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let label = match &screen.folder {
            Some(folder) => safe_text(&folder.name(), 80),
            None if screen.local() && screen.folders_searching => fl!("chat-first-looking-folder"),
            None => fl!("chat-first-choose-folder"),
        };
        let mark = folder_mark(
            15.,
            if screen.folder.is_some() {
                theme.primary()
            } else {
                theme.muted
            },
        );
        div()
            .flex_none()
            .mx(px(14.))
            .h(px(42.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_b(px(12.))
            .border_1()
            .border_t_0()
            .border_color(rgb(mix(theme.background, theme.foreground, 11)))
            .child(self.first_chip(
                "first-folder",
                mark.into_any_element(),
                label,
                screen.menu == Some(Menu::Folders),
                Menu::Folders,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.muted))
                    .children(screen.folder.as_ref().map(shown_path)),
            )
            .children(
                screen
                    .folder
                    .as_ref()
                    .and_then(|folder| folder.branch.as_deref())
                    .map(|branch| {
                        div()
                            .flex_none()
                            .max_w(px(200.))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_color(rgb(theme.subtext()))
                            .child(icon("icons/git-branch.svg", theme.muted))
                            .child(div().min_w_0().truncate().child(safe_text(branch, 120)))
                    }),
            )
    }

    fn first_machines<'a>(&'a self, screen: &'a Screen) -> Vec<Machine<'a>> {
        let mut machines: Vec<Machine> = self
            .endpoints
            .iter()
            .enumerate()
            .filter(|(_, endpoint)| endpoint.enabled)
            .map(|(index, endpoint)| {
                let remote = endpoint.connection.target.is_remote();
                let agents: Vec<&str> = self
                    .probed_chat_agents_at(index)
                    .unwrap_or_default()
                    .iter()
                    .take(3)
                    .map(|agent| agent.display_name())
                    .collect();
                let online = !remote || self.live_at(index).status.is_connected();
                Machine::Ours {
                    detail: if !agents.is_empty() {
                        agents.join(", ")
                    } else if !remote {
                        fl!("chat-first-local-detail")
                    } else if online {
                        fl!("chat-home-online")
                    } else {
                        fl!("dispatch-tag-offline")
                    },
                    id: &endpoint.id,
                    name: if !remote && cfg!(target_os = "macos") {
                        fl!("chat-first-mac")
                    } else if !remote {
                        fl!("chat-home-local")
                    } else {
                        safe_text(&endpoint.label, 80)
                    },
                    online,
                    picked: endpoint.id == screen.computer.id,
                }
            })
            .collect();
        // The picked one keeps a card however many come before it.
        if let Some(at) = machines
            .iter()
            .position(|machine| matches!(machine, Machine::Ours { picked: true, .. }))
            && at >= CARDS - 1
        {
            let picked = machines.remove(at);
            machines.insert(1, picked);
        }
        machines.extend(
            screen
                .known
                .iter()
                .filter(|known| {
                    !self.endpoints.iter().any(|endpoint| {
                        matches!(&endpoint.connection.target,
                            sheprd_client::ConnectTarget::Ssh { target, .. } if known.saved_as(target))
                    })
                })
                .map(Machine::Known),
        );
        machines
    }

    fn first_computers(&self, screen: &Screen, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let machines = self.first_machines(screen);
        let alone = machines.len() == 1;
        let more = machines.len() > CARDS;
        let shown = if more { CARDS - 1 } else { machines.len() };
        let mut cards: Vec<AnyElement> = machines
            .iter()
            .take(shown)
            .enumerate()
            .map(|(index, machine)| self.first_computer_card(index, machine, cx))
            .collect();
        if more {
            let count = machines.len() - shown;
            cards.push(
                self.first_card("first-more", false)
                    .child(icon("icons/computer.svg", theme.subtext()))
                    .child(self.first_card_text(
                        fl!("chat-first-more", count = count),
                        fl!("chat-first-more-detail"),
                        None,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_first_menu(Menu::Computers, cx);
                    }))
                    .into_any_element(),
            );
        }
        if alone {
            cards.push(
                self.first_card("first-add-card", false)
                    .border_dashed()
                    .child(icon("icons/plus.svg", theme.subtext()))
                    .debug_selector(|| "first-add-card".into())
                    .child(self.first_card_text(
                        fl!("chat-first-add-card"),
                        fl!("chat-first-add-detail"),
                        None,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_first_menu(Menu::Add, cx);
                    }))
                    .into_any_element(),
            );
        }
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(9.))
            .child(
                div()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(rgb(theme.muted))
                    .child(fl!("chat-home-hosts"))
                    .when(!alone, |row| {
                        row.child(
                            div()
                                .id("first-add")
                                .debug_selector(|| "first-add".into())
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .cursor_pointer()
                                .text_color(rgb(theme.subtext()))
                                .hover(|link| link.text_color(rgb(theme.foreground)))
                                .child(icon("icons/plus.svg", theme.subtext()).size(px(12.)))
                                .child(fl!("chat-first-add"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_first_menu(Menu::Add, cx);
                                })),
                        )
                    }),
            )
            .child(div().h(px(54.)).flex().gap(px(10.)).children(cards))
    }

    fn first_card(&self, id: impl Into<ElementId>, picked: bool) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(if picked {
                theme.primary()
            } else {
                mix(theme.background, theme.foreground, 11)
            }))
            .when(picked, |card| {
                card.bg(rgb(mix(theme.background, theme.primary(), 6)))
            })
            .cursor_pointer()
            .hover(|card| card.border_color(rgb(theme.primary())))
    }

    fn first_card_text(&self, name: String, detail: String, online: Option<bool>) -> Div {
        let theme = &self.theme;
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .children(online.map(|online| {
                        div()
                            .flex_none()
                            .size(px(7.))
                            .rounded_full()
                            .bg(rgb(if online {
                                theme.palette[2]
                            } else {
                                theme.muted
                            }))
                    })),
            )
            .child(
                div()
                    .truncate()
                    .text_size(self.chat_small_text())
                    .text_color(rgb(theme.muted))
                    .child(detail),
            )
    }

    fn first_computer_card(
        &self,
        index: usize,
        machine: &Machine<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        match machine {
            Machine::Ours {
                id,
                name,
                detail,
                online,
                picked,
            } => {
                let id = (*id).to_owned();
                self.first_card(("first-computer", index), *picked)
                    .debug_selector(move || format!("first-computer-{index}"))
                    .child(icon(
                        "icons/computer.svg",
                        if *picked {
                            theme.primary()
                        } else {
                            theme.subtext()
                        },
                    ))
                    .child(self.first_card_text(name.clone(), detail.clone(), Some(*online)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.pick_first_computer(&id, cx);
                    }))
                    .into_any_element()
            }
            Machine::Known(known) => {
                let target = known.target.clone();
                self.first_card(("first-computer", index), false)
                    .debug_selector(move || format!("first-computer-{index}"))
                    .child(icon("icons/terminal.svg", theme.subtext()))
                    .child(self.first_card_text(
                        safe_text(&known.name, 80),
                        fl!("chat-first-known", source = known.source.clone()),
                        None,
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.add_first_computer(Some(&target), window, cx);
                    }))
                    .into_any_element()
            }
        }
    }

    /// Agents to sign in to or install, when none can take the prompt.
    fn first_agent_rows(&self, installed: &[Agent], cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let offered = if installed.is_empty() {
            &OFFERED[..]
        } else {
            installed
        };
        let signed_out = !installed.is_empty();
        div()
            .debug_selector(|| "first-no-agent".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("chat-first-no-agent")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .children(offered.iter().take(3).enumerate().map(|(index, agent)| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .id(("first-get-agent", index))
                            .h(px(40.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .rounded(px(corners::CONTROL))
                            .border_1()
                            .border_color(rgb(mix(theme.background, theme.foreground, 11)))
                            .cursor_pointer()
                            .hover(|row| row.border_color(rgb(theme.primary())))
                            .child(icon(agent_icon(agent.display_name()), theme.foreground))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(agent.display_name()),
                            )
                            .child(div().text_color(rgb(theme.primary())).child(if signed_out {
                                fl!("chat-first-sign-in")
                            } else {
                                fl!("chat-first-install")
                            }))
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.stop_propagation();
                                #[cfg(not(test))]
                                crate::settings_window::open_chat(cx.weak_entity(), cx);
                            }))
                    })),
            )
    }

    fn first_menu(&self, menu: Menu, screen: &Screen, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let heading = |text: String| {
            div()
                .px(px(10.))
                .pt(px(6.))
                .pb(px(4.))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.muted))
                .child(text)
        };
        let panel = div()
            .id("first-menu")
            .debug_selector(|| "first-menu".into())
            .occlude()
            .absolute()
            .left(px(14.))
            .w(px(460.))
            .max_w_full()
            .max_h(px(300.))
            .overflow_y_scroll()
            .p(px(6.))
            .flex()
            .flex_col()
            .rounded(px(corners::PANEL))
            .bg(rgb(theme.background))
            .border_1()
            .border_color(rgb(mix(theme.background, theme.foreground, 11)))
            .shadow_lg()
            .on_click(|_, _, cx| cx.stop_propagation());
        let panel = match menu {
            Menu::Agents => {
                panel
                    .top_0()
                    .children(self.first_agents(screen).into_iter().enumerate().map(
                        |(index, agent)| {
                            self.first_row(
                                ("first-agent-row", index),
                                icon(agent_icon(agent.display_name()), theme.foreground)
                                    .into_any_element(),
                                agent.display_name().to_owned(),
                                String::new(),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(screen) = &mut this.chats.home.screen {
                                        screen.agent_picked = Some(agent);
                                        screen.menu = None;
                                    }
                                    cx.notify();
                                },
                            ))
                        },
                    ))
            }
            Menu::Folders => {
                let folders = self.first_folders(screen);
                panel
                    .top(px(40.))
                    .when(!folders.is_empty(), |panel| {
                        panel.child(heading(fl!("chat-first-recent")))
                    })
                    .children(folders.into_iter().enumerate().map(|(index, folder)| {
                        self.first_row(
                            ("first-folder-row", index),
                            folder_mark(14., theme.primary()).into_any_element(),
                            safe_text(&folder.name(), 80),
                            shown_path(&folder),
                        )
                        .debug_selector(move || format!("first-folder-row-{index}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.pick_first_folder(folder.clone(), cx);
                        }))
                    }))
                    .when(screen.local(), |panel| {
                        panel.child(
                            self.first_row(
                                "first-choose",
                                folder_mark(14., theme.muted).into_any_element(),
                                fl!("chat-first-browse"),
                                String::new(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.choose_first_folder(cx);
                            })),
                        )
                    })
            }
            Menu::Add => panel
                .left_auto()
                .right_0()
                .top(px(118.))
                .children(self.first_add_rows(cx)),
            Menu::Computers => panel.top(px(100.)).children(
                self.first_machines(screen)
                    .into_iter()
                    .enumerate()
                    .map(|(index, machine)| match machine {
                        Machine::Ours {
                            id, name, detail, ..
                        } => {
                            let id = id.to_owned();
                            self.first_row(
                                ("first-computer-row", index),
                                icon("icons/computer.svg", theme.subtext()).into_any_element(),
                                name,
                                detail,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.pick_first_computer(&id, cx);
                                },
                            ))
                        }
                        Machine::Known(known) => {
                            let target = known.target.clone();
                            self.first_row(
                                ("first-computer-row", index),
                                icon("icons/terminal.svg", theme.subtext()).into_any_element(),
                                safe_text(&known.name, 80),
                                known.source.clone(),
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.add_first_computer(Some(&target), window, cx);
                                },
                            ))
                        }
                    }),
            ),
        };
        panel.into_any_element()
    }

    fn first_row(
        &self,
        id: impl Into<ElementId>,
        mark: AnyElement,
        name: String,
        detail: String,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .flex_none()
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme.active)))
            .child(mark)
            .child(
                div()
                    .flex_none()
                    .max_w(px(200.))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.muted))
                    .child(detail),
            )
    }
}
