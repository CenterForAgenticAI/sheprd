//! The agents that hold a key to the machines.

use super::{
    shell::{AppView, Page, empty},
    theme::Palette,
    widgets::{Weight, button, icon, prompt_card, section},
};
use gpui::{ClickEvent, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use sheprd_vm_menubar::{
    agents,
    model::{MenuAction, THIS_COMPUTER},
};

impl AppView {
    /// How to let an agent use the machines, and those that hold a key.
    pub(super) fn agents_page(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let copy = self.copy_prompt_button(colors, cx);
        div()
            .child(
                div()
                    .pb(px(12.))
                    .text_color(colors.sub)
                    .child(format!("Paste this prompt into Claude, Codex or any agent on {THIS_COMPUTER} that supports MCP. It sets itself up to use your virtual machines, and needs no key.")),
            )
            .child(
                div().max_w(px(690.)).child(prompt_card(
                    self.data.snapshot.setup_prompt(),
                    vec![copy],
                    colors,
                )),
            )
            .child(section("Agents with a key").pt(px(22.)).pb(px(2.)))
            .child(self.agents_list(colors, cx))
    }

    fn copy_prompt_button(&self, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let copying = self.pending("setup/").map(|pending| pending.label);
        button(
            "copy-prompt",
            Some("icons/copy.svg"),
            copying.unwrap_or("Copy prompt"),
            Weight::Primary,
            copying.is_none(),
            colors,
        )
        .when(copying.is_none(), |button| {
            button.on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.act(MenuAction::CopySetupPrompt, cx);
            }))
        })
    }

    /// The keys and how to make one, for the Agents page and the settings.
    pub(crate) fn agents_list(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let events = self
            .data
            .history
            .as_ref()
            .map_or(&[][..], |history| &history.events);
        let keys = agents::keys(
            &self.data.snapshot.tokens,
            events,
            &self.clock,
            self.data.now_ms,
        );
        let none = keys.is_empty();
        div()
            .children(keys.into_iter().map(|key| {
                let (id, name) = (key.id.clone(), key.name.clone());
                let pending = self.pending(&format!("key/{id}"));
                let revoke = button(
                    SharedString::from(format!("revoke-{id}")),
                    None,
                    pending.map_or("Revoke", |pending| pending.label),
                    Weight::Danger,
                    pending.is_none(),
                    colors,
                );
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(icon(key.icon, colors.sub))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(key.name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(colors.sub)
                                    .child(key.used),
                            ),
                    )
                    .child(revoke.when(pending.is_none(), |revoke| {
                        revoke.on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                            view.ask_revoke(id.clone(), &name, window, cx);
                        }))
                    }))
            }))
            .when(none, |list| {
                list.child(empty(
                    "None yet. A key is for an agent you want to list here and be able to revoke.",
                    colors,
                ))
            })
            .child(self.connect_buttons(colors, cx))
            .child(
                div()
                    .pt(px(14.))
                    .max_w(px(560.))
                    .text_size(px(12.))
                    .text_color(colors.faint)
                    .child("Agents you run in Sheprd, and those set up with the prompt, need no key. They show in Overview while they use a machine."),
            )
    }

    fn connect_buttons(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let connecting = self.pending("connect/").is_some();
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .pt(px(12.))
            // Its own page shows the prompt in full.
            .when(self.page != Page::Agents, |buttons| {
                buttons.child(self.copy_prompt_button(colors, cx))
            })
            .child(
                button(
                    "connect",
                    Some("icons/plus.svg"),
                    if connecting {
                        "Connecting…"
                    } else {
                        "Connect with a key"
                    },
                    Weight::Plain,
                    !connecting,
                    colors,
                )
                .when(!connecting, |button| {
                    button.on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.ask_connect(window, cx);
                    }))
                }),
            )
            .child(
                button(
                    "copy-setup",
                    Some("icons/copy.svg"),
                    "Copy settings for one app",
                    Weight::Plain,
                    true,
                    colors,
                )
                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                    view.act(MenuAction::CopyStdioMcpConfig, cx);
                })),
            )
    }
}
