//! Settings > Commit signing: whether each commit waits for the person, the
//! one key agents sign with, putting it on GitHub, and each computer that has
//! it or may, with a way to take it back (`crate::commit_keys`). What cannot
//! be undone asks by a second click.
// i18n: migrated

use super::{SettingsWindow, ui};
use crate::{
    commit_keys::{Busy, CommitKeys, Computer, HERE, State},
    control::protocol::signing::Protection,
    i18n::fl,
    settings_window::Section,
};
use gpui::{
    App, ClipboardItem, Context, Div, Role, Subscription, Toggled, WeakEntity, div, prelude::*, px,
    rgb,
};

const GITHUB: &str = "https://github.com/settings/ssh/new";

/// The page's state while it shows.
#[derive(Default)]
pub(in crate::settings_window) struct SigningPage {
    /// The button that waits for a second click.
    confirm: Option<Confirm>,
    /// The public key was copied, so its button says so.
    copied: bool,
    /// Follows the key while the page shows.
    keys: Option<Subscription>,
}

/// Opens Settings at Commit signing.
pub(crate) fn open(source: WeakEntity<crate::SheprdWindow>, cx: &mut App) {
    crate::settings_window::open(source, cx);
    crate::settings_window::open::once_open(
        |view, window, cx| {
            view.select_section(Section::CommitSigning, window, cx);
        },
        cx,
    );
}

/// The button whose second click acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::settings_window) enum Confirm {
    Replace,
    Remove,
    /// A computer that left the fleet, by id.
    Forget(String),
}

/// What a computer's row says.
pub(in crate::settings_window) fn state_line(computer: &Computer) -> String {
    let line = match (computer.state, computer.protection) {
        (State::Holds, Some(Protection::Tpm)) => fl!("settings-signing-holds-tpm"),
        (State::Holds, Some(Protection::Keyring)) => fl!("settings-signing-holds-keyring"),
        (State::Holds, _) => fl!("settings-signing-holds-keychain"),
        (State::Left, _) => return fl!("settings-signing-left"),
        (State::New, _) => fl!("settings-signing-new"),
        (State::Old, _) => fl!("settings-signing-old"),
        (State::Other, _) => fl!("settings-signing-other"),
        (State::Removed, _) => fl!("settings-signing-removed"),
        (State::Unprotected, _) => fl!("settings-signing-unprotected"),
        (State::Unreachable, _) => fl!("settings-signing-unreachable"),
        (State::Waiting, _) => fl!("settings-signing-waiting"),
    };
    if computer.kept && computer.state != State::Holds {
        return format!("{line} {}", fl!("settings-signing-may-have"));
    }
    line
}

impl SettingsWindow {
    /// The page shows: hear what changed on the computers meanwhile, and
    /// redraw as they answer.
    pub(in crate::settings_window) fn open_commit_signing(&mut self, cx: &mut Context<Self>) {
        CommitKeys::check(cx);
        self.signing.keys = Some(cx.observe_global::<CommitKeys>(|_, cx| cx.notify()));
    }

    pub(in crate::settings_window) fn close_commit_signing(&mut self) {
        self.signing = SigningPage::default();
    }

    pub(in crate::settings_window) fn render_commit_signing(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme.clone();
        let mut page = div().flex().flex_col();
        if CommitKeys::managed(cx) {
            let rows = [false, true].map(|confirm| self.signing_mode_row(confirm, cx));
            page = page.child(
                div()
                    .id("signing-mode")
                    .role(Role::RadioGroup)
                    .aria_label(fl!("settings-signing-mode"))
                    .mt(px(8.))
                    .child(ui::rows_card(&theme, rows.into())),
            );
        }
        page.child(ui::rows_card(&theme, self.commit_key_rows(cx)).mt(px(8.)))
    }

    /// One of the two ways, picked anywhere on its button.
    fn signing_mode_row(&self, confirm: bool, cx: &mut Context<Self>) -> ui::Row {
        let theme = &self.theme;
        let on = CommitKeys::confirms(cx) == confirm;
        let (id, title, detail) = if confirm {
            (
                "signing-mode-confirm",
                fl!("settings-signing-confirm"),
                fl!("settings-signing-confirm-description"),
            )
        } else {
            (
                "signing-mode-auto",
                fl!("settings-signing-auto"),
                fl!("settings-signing-auto-description"),
            )
        };
        let mark = div()
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(if on { theme.primary() } else { theme.subtext() }))
            .when(on, |mark| {
                mark.child(div().size(px(8.)).rounded_full().bg(rgb(theme.primary())))
            });
        let pick = div()
            .id(format!("{id}-pick"))
            .debug_selector(move || format!("{id}-pick"))
            .p(px(6.))
            .cursor_pointer()
            .role(Role::RadioButton)
            .aria_label(title.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .child(mark)
            .on_click(cx.listener(move |_, _, _, cx| {
                CommitKeys::set_confirm(cx, confirm);
                cx.notify();
            }));
        ui::row(theme, id, title).description(detail).control(pick)
    }

    fn commit_key_confirm(&mut self, ask: Confirm, cx: &mut Context<Self>) {
        if self.signing.confirm.take().as_ref() == Some(&ask) {
            match ask {
                Confirm::Replace => CommitKeys::create(cx),
                Confirm::Remove => CommitKeys::remove(cx),
                Confirm::Forget(id) => CommitKeys::forget(cx, &id),
            }
        } else {
            self.signing.confirm = Some(ask);
        }
        cx.notify();
    }

    fn commit_key_rows(&self, cx: &mut Context<Self>) -> Vec<ui::Row> {
        let theme = &self.theme;
        let busy = CommitKeys::busy(cx);
        let idle = busy.is_none();
        let mut row = ui::row(theme, "signing-key", fl!("settings-signing-key"));
        if !CommitKeys::managed(cx) {
            return vec![row.description(fl!("settings-signing-elsewhere"))];
        }
        if let Some(error) = CommitKeys::error(cx) {
            row = row.dot(theme.ink(theme.palette[1])).description(fl!(
                "settings-signing-failed",
                error = crate::notifications::safe_text(&error, 200)
            ));
        }
        let Some(public) = CommitKeys::public(cx) else {
            if CommitKeys::error(cx).is_none() {
                row = row.description(fl!("settings-signing-description"));
            }
            let label = if idle {
                fl!("settings-signing-create")
            } else {
                fl!("settings-signing-working")
            };
            let create = ui::primary_button(theme, "signing-create", label, idle)
                .when(idle, |button| {
                    button.on_click(cx.listener(|_, _, _, cx| CommitKeys::create(cx)))
                });
            let mut rows = vec![row.control(create)];
            rows.extend(self.commit_key_computers(cx));
            return rows;
        };

        let confirm = self.signing.confirm.as_ref();
        let replace = match (busy, confirm) {
            (Some(Busy::Creating), _) => fl!("settings-signing-working"),
            (_, Some(Confirm::Replace)) => fl!("settings-signing-replace-confirm"),
            _ => fl!("settings-signing-replace"),
        };
        let remove = match (busy, confirm) {
            (Some(Busy::Removing), _) => fl!("settings-signing-working"),
            (_, Some(Confirm::Remove)) => fl!("settings-signing-remove-confirm"),
            _ => fl!("settings-signing-remove"),
        };
        if CommitKeys::error(cx).is_none() {
            row = row
                .dot(theme.ink(theme.palette[2]))
                .description(fl!("settings-signing-on"));
        }
        row = row
            .control(
                ui::button(theme, "signing-replace", replace, idle).when(idle, |button| {
                    button.on_click(cx.listener(|this, _, _, cx| {
                        this.commit_key_confirm(Confirm::Replace, cx);
                    }))
                }),
            )
            .control(
                ui::button(theme, "signing-remove", remove, idle).when(idle, |button| {
                    button.on_click(cx.listener(|this, _, _, cx| {
                        this.commit_key_confirm(Confirm::Remove, cx);
                    }))
                }),
            );

        let copy = if self.signing.copied {
            fl!("settings-signing-copied")
        } else {
            fl!("settings-signing-copy")
        };
        let copied = public.clone();
        let github = ui::row(theme, "signing-github", fl!("settings-signing-github"))
            .description(fl!("settings-signing-github-description"))
            .control(
                ui::button(theme, "signing-copy", copy, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        this.signing.copied = true;
                        cx.notify();
                    },
                )),
            )
            .control(
                ui::primary_button(
                    theme,
                    "signing-open-github",
                    fl!("settings-signing-open-github"),
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(public.clone()));
                    this.signing.copied = true;
                    cx.open_url(GITHUB);
                    cx.notify();
                })),
            );

        let mut rows = vec![row, github];
        rows.extend(self.commit_key_computers(cx));
        rows
    }

    /// A row for each computer, with what can be done there.
    fn commit_key_computers(&self, cx: &mut Context<Self>) -> Vec<ui::Row> {
        let theme = &self.theme;
        let computers = CommitKeys::computers(cx);
        if computers.is_empty() {
            return Vec::new();
        }
        let asking = computers
            .iter()
            .any(|computer| CommitKeys::asking(cx, &computer.id));
        let check = if asking {
            fl!("settings-signing-checking")
        } else {
            fl!("settings-signing-check")
        };
        let kept = computers.iter().filter(|computer| computer.kept).count();
        let head = ui::row(
            theme,
            "signing-computers",
            fl!("settings-signing-computers"),
        )
        .description(fl!("settings-signing-computers-count", count = kept))
        .control(
            ui::button(theme, "signing-check", check, !asking).when(!asking, |button| {
                button.on_click(cx.listener(|_, _, _, cx| CommitKeys::check(cx)))
            }),
        );
        let made = CommitKeys::public(cx).is_some();
        let rows: Vec<_> = computers
            .iter()
            .map(|computer| self.commit_key_computer(computer, made, cx))
            .collect();
        std::iter::once(head).chain(rows).collect()
    }

    fn commit_key_computer(
        &self,
        computer: &Computer,
        made: bool,
        cx: &mut Context<Self>,
    ) -> ui::Row {
        let theme = &self.theme;
        let Computer { id, state, .. } = computer;
        let name = crate::notifications::safe_text(&computer.name, 80);
        let title = if id == HERE {
            fl!("settings-signing-here", name = name)
        } else {
            name
        };
        let color = match state {
            State::Holds => theme.palette[2],
            _ if computer.kept => theme.palette[3],
            _ => theme.palette[8],
        };
        let mut row = ui::row(theme, format!("signing-on-{id}"), title)
            .dot(theme.ink(color))
            .description(state_line(computer));
        let idle = !CommitKeys::asking(cx, id);
        let copy = match state {
            State::Other => Some(fl!("settings-signing-use-this")),
            State::New | State::Removed => Some(fl!("settings-signing-copy-here")),
            _ => None,
        };
        if let Some(label) = copy.filter(|_| made) {
            let to = id.clone();
            let button = ui::button(theme, format!("signing-copy-to-{id}"), label, idle);
            row = row.control(button.when(idle, |button| {
                button.on_click(cx.listener(move |_, _, _, cx| CommitKeys::copy_to(cx, &to)))
            }));
        }
        if *state == State::Left {
            let ask = Confirm::Forget(id.clone());
            let label = if self.signing.confirm.as_ref() == Some(&ask) {
                fl!("settings-signing-forget-confirm")
            } else {
                fl!("settings-signing-forget")
            };
            let button = ui::button(theme, format!("signing-forget-{id}"), label, true);
            row = row.control(button.on_click(cx.listener(move |this, _, _, cx| {
                this.commit_key_confirm(ask.clone(), cx);
            })));
        } else if computer.kept || *state == State::Other {
            let from = id.clone();
            let label = if idle {
                fl!("settings-signing-remove")
            } else {
                fl!("settings-signing-working")
            };
            let button = ui::button(theme, format!("signing-remove-from-{id}"), label, idle);
            row = row.control(button.when(idle, |button| {
                button.on_click(cx.listener(move |_, _, _, cx| CommitKeys::remove_from(cx, &from)))
            }));
        }
        row
    }
}
