//! Settings > Commit signing: whether each commit waits for the person or is
//! signed on their phone, the one key agents sign with, putting it on GitHub,
//! and each computer that has it or may, with a way to take it back
//! (`crate::commit_keys`). What cannot
//! be undone asks by a second click.
// i18n: migrated

use super::{SettingsWindow, ui};
use crate::{
    commit_keys::{Busy, CommitKeys, Computer, Device, HERE, State},
    control::protocol::signing::{Approval, Protection},
    i18n::fl,
    settings_window::Section,
};
use gpui::{
    App, ClipboardItem, Context, Div, Role, Subscription, WeakEntity, div, prelude::*, px, rgb,
};

use sheprd_remote_control::control::signing::sshsig;

const GITHUB: &str = "https://github.com/settings/ssh/new";

/// The page's state while it shows.
#[derive(Default)]
pub(in crate::settings_window) struct SigningPage {
    /// The button that waits for a second click.
    confirm: Option<Confirm>,
    /// The public key last copied, so its button says so.
    copied: Option<String>,
    /// The person picked to sign on their phone, and has yet to confirm it,
    /// or to set the phone up.
    switching: bool,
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
pub(in crate::settings_window) fn state_line(computer: &Computer, approval: Approval) -> String {
    let line = match (computer.state, computer.protection) {
        (State::Holds, Some(Protection::Tpm)) => fl!("settings-signing-holds-tpm"),
        (State::Holds, Some(Protection::Keyring)) => fl!("settings-signing-holds-keyring"),
        (State::Holds, _) => fl!("settings-signing-holds-keychain"),
        (State::Left, _) => return fl!("settings-signing-left"),
        (State::New, _) => fl!("settings-signing-new"),
        (State::Old, _) => fl!("settings-signing-old"),
        (State::Other, _) => fl!("settings-signing-other"),
        (State::Phone, _) => fl!("settings-signing-asks-phone"),
        (State::Phoneless, _) => fl!("settings-signing-phoneless"),
        (State::Removed, _) => fl!("settings-signing-removed"),
        (State::Unprotected, _) => fl!("settings-signing-unprotected"),
        (State::Unreachable, _) => fl!("settings-signing-unreachable"),
        (State::Waiting, _) => fl!("settings-signing-waiting"),
    };
    let may_have = computer.kept && computer.state != State::Holds;
    [
        Some(line),
        may_have.then(|| fl!("settings-signing-may-have")),
        computer.unasked.then(|| match approval {
            Approval::Phone => fl!("settings-signing-unasked-phone"),
            Approval::Ask | Approval::AtOnce => fl!("settings-signing-unasked"),
        }),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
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
            let rows = [Approval::AtOnce, Approval::Ask, Approval::Phone]
                .map(|approval| self.signing_mode_row(approval, cx));
            page = page.child(
                div()
                    .id("signing-mode")
                    .role(Role::RadioGroup)
                    .aria_label(fl!("settings-signing-mode"))
                    .mt(px(8.))
                    .child(ui::rows_card(&theme, rows.into())),
            );
        }
        if self.signing.switching && CommitKeys::approval(cx) != Approval::Phone {
            page = page.child(ui::rows_card(&theme, vec![self.signing_switch(cx)]).mt(px(8.)));
        }
        if CommitKeys::managed(cx) && CommitKeys::approval(cx) == Approval::Phone {
            return page
                .child(ui::rows_card(&theme, self.signing_devices(cx)).mt(px(8.)))
                .child(ui::rows_card(&theme, self.commit_key_computers(cx)).mt(px(8.)));
        }
        page.child(ui::rows_card(&theme, self.commit_key_rows(cx)).mt(px(8.)))
    }

    /// The last step before the phone signs: it takes the shared key from
    /// every computer. Without a phone that signs, how to set one up.
    fn signing_switch(&self, cx: &mut Context<Self>) -> ui::Row {
        let theme = &self.theme;
        let cancel = ui::button(
            theme,
            "signing-phone-cancel",
            fl!("settings-signing-phone-cancel"),
            true,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.signing.switching = false;
            cx.notify();
        }));
        let devices = CommitKeys::devices(cx);
        if devices.is_empty() {
            return ui::row(
                theme,
                "signing-phone-setup",
                fl!("settings-signing-phone-setup"),
            )
            .description(fl!("settings-signing-phone-setup-description"))
            .control(cancel);
        }
        let names: Vec<_> = devices
            .iter()
            .map(|device| crate::notifications::safe_text(&device.name, 80))
            .collect();
        let idle = CommitKeys::busy(cx).is_none();
        let label = fl!("settings-signing-phone-switch");
        ui::row(
            theme,
            "signing-phone-confirm",
            fl!("settings-signing-phone-confirm"),
        )
        .description(fl!(
            "settings-signing-phone-confirm-description",
            devices = names.join(", ")
        ))
        .control(cancel)
        .control(
            ui::primary_button(theme, "signing-phone-switch", label, idle).when(idle, |button| {
                button.on_click(cx.listener(|this, _, _, cx| {
                    this.signing.switching = false;
                    CommitKeys::choose(cx, Approval::Phone);
                    cx.notify();
                }))
            }),
        )
    }

    /// The phones and tablets that sign, each with the key GitHub has to know.
    fn signing_devices(&self, cx: &mut Context<Self>) -> Vec<ui::Row> {
        let theme = &self.theme;
        let mut head = ui::row(theme, "signing-devices", fl!("settings-signing-devices"));
        head = match CommitKeys::error(cx) {
            Some(error) => head.dot(theme.ink(theme.palette[1])).description(fl!(
                "settings-signing-failed",
                error = crate::notifications::safe_text(&error, 200)
            )),
            None => head.description(fl!("settings-signing-devices-description")),
        };
        let devices = CommitKeys::devices(cx);
        if devices.is_empty() {
            let none = ui::row(
                theme,
                "signing-no-device",
                fl!("settings-signing-no-device"),
            )
            .dot(theme.ink(theme.palette[3]))
            .description(fl!("settings-signing-no-device-description"));
            return vec![head, none];
        }
        let rows = devices.into_iter().enumerate().map(|(index, device)| {
            let Device {
                name,
                public,
                fingerprint,
            } = device;
            ui::row(
                theme,
                format!("signing-device-{index}"),
                crate::notifications::safe_text(&name, 80),
            )
            .dot(theme.ink(theme.palette[2]))
            .description(fingerprint.unwrap_or_default())
            .control(self.copy_key(format!("signing-device-copy-{index}"), public, cx))
        });
        std::iter::once(head).chain(rows).collect()
    }

    fn copy_key(
        &self,
        id: String,
        public: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = if self.signing.copied.as_ref() == Some(&public) {
            fl!("settings-signing-copied")
        } else {
            fl!("settings-signing-copy")
        };
        ui::button(&self.theme, id, label, true).on_click(cx.listener(move |this, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(public.clone()));
            this.signing.copied = Some(public.clone());
            cx.notify();
        }))
    }

    /// One of the three ways, picked anywhere on its row.
    fn signing_mode_row(&self, approval: Approval, cx: &mut Context<Self>) -> ui::Row {
        let theme = &self.theme;
        let on = CommitKeys::approval(cx) == approval;
        let (id, title, detail) = match approval {
            Approval::Ask => (
                "signing-mode-confirm",
                fl!("settings-signing-confirm"),
                fl!("settings-signing-confirm-description"),
            ),
            Approval::Phone => (
                "signing-mode-phone",
                fl!("settings-signing-phone"),
                fl!("settings-signing-phone-description"),
            ),
            Approval::AtOnce => (
                "signing-mode-auto",
                fl!("settings-signing-auto"),
                fl!("settings-signing-auto-description"),
            ),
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
        let mut row = ui::row(theme, id, title);
        if approval == Approval::Phone {
            row = row.mark(
                fl!("settings-signing-strongest"),
                theme.ink(theme.palette[2]),
            );
        }
        row.description(detail).control(mark).pick(
            on,
            cx.listener(move |this, _, _, cx| {
                this.signing.switching = approval == Approval::Phone;
                if this.signing.switching {
                    // A phone may have been set up a moment ago.
                    CommitKeys::check(cx);
                } else {
                    CommitKeys::choose(cx, approval);
                }
                cx.notify();
            }),
        )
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

        let print = ui::row(
            theme,
            "signing-fingerprint",
            fl!("settings-signing-fingerprint"),
        )
        .description(sshsig::fingerprint(&public).unwrap_or_default());
        let github = ui::row(theme, "signing-github", fl!("settings-signing-github"))
            .description(fl!("settings-signing-github-description"))
            .control(self.copy_key("signing-copy".into(), public.clone(), cx))
            .control(
                ui::primary_button(
                    theme,
                    "signing-open-github",
                    fl!("settings-signing-open-github"),
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(public.clone()));
                    this.signing.copied = Some(public.clone());
                    cx.open_url(GITHUB);
                    cx.notify();
                })),
            );

        let mut rows = vec![row, print, github];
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
        let on_phone = CommitKeys::approval(cx) == Approval::Phone;
        let (title, detail) = if on_phone {
            (
                fl!("settings-signing-computers-phone"),
                fl!("settings-signing-computers-phone-count", count = kept),
            )
        } else {
            (
                fl!("settings-signing-computers"),
                fl!("settings-signing-computers-count", count = kept),
            )
        };
        let head = ui::row(theme, "signing-computers", title)
            .description(detail)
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
            State::Holds | State::Phone => theme.palette[2],
            State::Phoneless => theme.palette[3],
            _ if computer.kept => theme.palette[3],
            _ => theme.palette[8],
        };
        let mut row = ui::row(theme, format!("signing-on-{id}"), title)
            .dot(theme.ink(color))
            .description(state_line(computer, CommitKeys::approval(cx)));
        let idle = !CommitKeys::asking(cx, id);
        let copy = match state {
            State::Other => Some(fl!("settings-signing-use-this")),
            State::New | State::Removed | State::Phone | State::Phoneless => {
                Some(fl!("settings-signing-copy-here"))
            }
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
