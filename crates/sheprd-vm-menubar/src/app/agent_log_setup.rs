//! How an agent gets to write to the agent log: a prompt the person pastes
//! into it, here or on another computer reached over SSH.

use super::{
    sheets::{Field, Sheet, words},
    shell::{AppView, Page},
    theme::{CARD_RADIUS, Palette},
    widgets::{Weight, button, icon_button, prompt_card, section, segments},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, SharedString, Window, div,
    prelude::*, px,
};
use gpui_kit::component::input::Input;
use sheprd_machine_broker_client::protocol::{LogComputer, LogLink};
use sheprd_vm_menubar::{
    agent_log,
    model::{MenuAction, THIS_COMPUTER, THIS_COMPUTER_LABEL},
};

/// Where the agent runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Here,
    Elsewhere,
}

const PLACES: [(Place, &str); 2] = [
    (Place::Here, THIS_COMPUTER_LABEL),
    (Place::Elsewhere, "Another computer"),
];

impl AppView {
    pub(crate) fn ask_log_setup(
        &mut self,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = Self::field_with(String::new(), window, cx);
        host.input.update(cx, |input, cx| {
            input.set_placeholder("me@server", window, cx);
        });
        self.show_sheet(Sheet::LogSetup { place, host }, window, cx);
    }

    fn choose_place(&mut self, choice: Place, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Sheet::LogSetup { place, host }) = &mut self.sheet {
            *place = choice;
            if choice == Place::Elsewhere {
                host.input.update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
        }
    }

    pub(super) fn log_setup_action(&self, place: Place, host: String) -> Option<MenuAction> {
        match place {
            Place::Here => Some(MenuAction::CopyLogPrompt),
            Place::Elsewhere if host.is_empty() || agent_log::host_problem(&host).is_some() => None,
            Place::Elsewhere => Some(MenuAction::ConnectLogComputer(host)),
        }
    }

    pub(super) fn log_setup_form(
        &self,
        place: Place,
        host: &Field,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let view = cx.entity().downgrade();
        let mut form = vec![
            div()
                .flex()
                .child(segments(
                    "log-place",
                    &PLACES,
                    place,
                    colors,
                    move |choice, window, cx| {
                        let _ = view.update(cx, |view, cx| view.choose_place(choice, window, cx));
                    },
                ))
                .into_any_element(),
        ];
        if place == Place::Here {
            form.push(
                words(
                    format!("Paste the prompt into Claude, Codex or any agent on {THIS_COMPUTER} that supports MCP. It sets itself up, and shows you the rule it will follow. It needs no key."),
                    colors,
                )
                .into_any_element(),
            );
            return form;
        }
        let typed = host.input.read(cx).value();
        let problem = agent_log::host_problem(typed.trim());
        form.push(
            words(
                format!("Sheprd VM keeps an SSH connection to that computer, which agents there log through. SSH must work without asking for a password. While {THIS_COMPUTER} sleeps, agents there cannot log."),
                colors,
            )
            .into_any_element(),
        );
        form.push(
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(div().flex_none().w(px(70.)).child("SSH host"))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&host.input).aria_label("SSH host")),
                        ),
                )
                .children(problem.map(|problem| {
                    div()
                        .pl(px(82.))
                        .text_size(px(12.))
                        .text_color(colors.danger)
                        .child(problem)
                }))
                .into_any_element(),
        );
        form.push(
            words(
                "The prompt holds a key that can only write to this log. Paste it only into an agent on that computer.",
                colors,
            )
            .into_any_element(),
        );
        let computers = self.log_computers();
        if !computers.is_empty() {
            form.push(
                div()
                    .child(section("Set up already"))
                    .children(
                        computers
                            .iter()
                            .map(|computer| self.log_computer(computer, colors, cx)),
                    )
                    .into_any_element(),
            );
        }
        form
    }

    pub(super) fn log_computers(&self) -> &[LogComputer] {
        self.data
            .agent_log
            .as_ref()
            .map_or(&[], |shown| &shown.computers)
    }

    fn log_computer(
        &self,
        computer: &LogComputer,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let host = computer.host.clone();
        let pending = self.pending(&format!("log/{host}")).map(|p| p.label);
        let again = MenuAction::ConnectLogComputer(host.clone());
        let remove = MenuAction::DisconnectLogComputer(host.clone());
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(8.))
            .child(link_dot(&computer.link, colors))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(host.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.sub)
                            .child(agent_log::link(computer)),
                    ),
            )
            .children(pending.map(|label| div().text_color(colors.sub).child(label)))
            .when(pending.is_none(), |row| {
                row.child(
                    icon_button(
                        SharedString::from(format!("log-again-{host}")),
                        "icons/copy.svg",
                        "Connect again and copy a new prompt",
                        Weight::Plain,
                        colors,
                    )
                    .on_click(cx.listener(
                        move |view, _: &ClickEvent, _, cx| {
                            view.act(again.clone(), cx);
                        },
                    )),
                )
                .child(
                    icon_button(
                        SharedString::from(format!("log-remove-{host}")),
                        "icons/trash.svg",
                        "Stop letting agents there log here",
                        Weight::Danger,
                        colors,
                    )
                    .on_click(cx.listener(
                        move |view, _: &ClickEvent, _, cx| {
                            view.act(remove.clone(), cx);
                        },
                    )),
                )
            })
    }

    /// The computers whose agents cannot log now, over the list.
    pub(super) fn log_trouble(
        &self,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<impl IntoElement + use<>> {
        self.log_computers()
            .iter()
            .filter(|computer| computer.link != LogLink::Connected)
            .map(|computer| {
                let failed = matches!(computer.link, LogLink::Failed { .. });
                let hover = colors.hover;
                div()
                    .id(SharedString::from(format!("log-link-{}", computer.host)))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(7.))
                    .mb(px(10.))
                    .rounded(CARD_RADIUS)
                    .border_1()
                    .border_color(colors.line)
                    .bg(colors.card)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .child(link_dot(&computer.link, colors))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(computer.host.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(colors.sub)
                            .child(agent_log::link(computer)),
                    )
                    .when(failed, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(colors.faint)
                                .child("Agents there cannot log"),
                        )
                    })
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.ask_log_setup(Place::Elsewhere, window, cx);
                    }))
            })
            .collect()
    }

    /// The page before any agent wrote to it.
    pub(super) fn log_welcome(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        debug_assert!(self.page == Page::AgentLog);
        let copying = self.pending("log/").map(|pending| pending.label);
        let step = |number: &'static str, text: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded_full()
                        .bg(colors.side)
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(number),
                )
                .child(text)
        };
        let copy = button(
            "copy-log-prompt",
            Some("icons/copy.svg"),
            copying.unwrap_or("Copy prompt"),
            Weight::Primary,
            copying.is_none(),
            colors,
        )
        .when(copying.is_none(), |button| {
            button.on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.act(MenuAction::CopyLogPrompt, cx);
            }))
        });
        let elsewhere = button(
            "log-elsewhere",
            Some("icons/computer.svg"),
            "Agent on another computer",
            Weight::Plain,
            true,
            colors,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
            view.ask_log_setup(Place::Elsewhere, window, cx);
        }));
        div().flex().justify_center().pt(px(14.)).child(
            div()
                .w_full()
                .max_w(px(690.))
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Ask an agent to log what it runs"),
                )
                .child(
                    div()
                        .pt(px(6.))
                        .pb(px(16.))
                        .text_center()
                        .text_color(colors.sub)
                        .child(format!("Paste this prompt into Claude, Codex or any agent on {THIS_COMPUTER} that supports MCP. It sets itself up.")),
                )
                .child(prompt_card(
                    self.data.snapshot.log_prompt(),
                    vec![elsewhere, copy],
                    colors,
                ))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .gap(px(10.))
                        .justify_between()
                        .px(px(4.))
                        .pt(px(16.))
                        .child(step("1", "Copy the prompt"))
                        .child(step("2", "Paste it into your agent"))
                        .child(step("3", "Its first entry shows up here")),
                )
                .child(
                    div()
                        .pt(px(16.))
                        .text_size(px(12.))
                        .text_color(colors.faint)
                        .child("No key is needed. This setup lets an agent write to the log, not use your machines."),
                ),
        )
    }
}

fn link_dot(link: &LogLink, colors: &Palette) -> Div {
    div()
        .flex_none()
        .size(px(8.))
        .rounded_full()
        .bg(match link {
            LogLink::Connected => colors.running,
            LogLink::Connecting => colors.need,
            LogLink::Failed { .. } => colors.danger,
        })
}
