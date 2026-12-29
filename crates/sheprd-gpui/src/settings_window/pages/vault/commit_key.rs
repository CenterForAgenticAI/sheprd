//! Settings > Vault's commit signing card: the key agents sign commits
//! with, putting it on GitHub, and each computer that has it or may, with a
//! way to take it back (`crate::commit_keys`). What cannot be undone asks by
//! a second click.

use super::{SettingsWindow, ui};
use crate::{
    commit_keys::{Busy, CommitKeys, Computer, HERE, State},
    control::protocol::signing::Protection,
    i18n::fl,
};
use gpui::{ClipboardItem, Context, prelude::*};

const GITHUB: &str = "https://github.com/settings/ssh/new";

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
        (State::Holds, Some(Protection::Tpm)) => fl!("settings-vault-commit-holds-tpm"),
        (State::Holds, Some(Protection::Keyring)) => fl!("settings-vault-commit-holds-keyring"),
        (State::Holds, _) => fl!("settings-vault-commit-holds-keychain"),
        (State::Left, _) => return fl!("settings-vault-commit-left"),
        (State::New, _) => fl!("settings-vault-commit-new"),
        (State::Old, _) => fl!("settings-vault-commit-old"),
        (State::Other, _) => fl!("settings-vault-commit-other"),
        (State::Removed, _) => fl!("settings-vault-commit-removed"),
        (State::Unprotected, _) => fl!("settings-vault-commit-unprotected"),
        (State::Unreachable, _) => fl!("settings-vault-commit-unreachable"),
        (State::Waiting, _) => fl!("settings-vault-commit-waiting"),
    };
    if computer.kept && computer.state != State::Holds {
        return format!("{line} {}", fl!("settings-vault-commit-may-have"));
    }
    line
}

impl SettingsWindow {
    /// Redraws as hosts answer while the page shows.
    pub(super) fn watch_commit_keys(&mut self, cx: &mut Context<Self>) {
        self.vault.commit_keys = Some(cx.observe_global::<CommitKeys>(|_, cx| cx.notify()));
    }

    fn commit_key_confirm(&mut self, ask: Confirm, cx: &mut Context<Self>) {
        if self.vault.commit_confirm.take().as_ref() == Some(&ask) {
            match ask {
                Confirm::Replace => CommitKeys::create(cx),
                Confirm::Remove => CommitKeys::remove(cx),
                Confirm::Forget(id) => CommitKeys::forget(cx, &id),
            }
        } else {
            self.vault.commit_confirm = Some(ask);
        }
        cx.notify();
    }

    pub(super) fn commit_key_rows(&self, cx: &mut Context<Self>) -> Vec<ui::Row> {
        let theme = &self.theme;
        let busy = CommitKeys::busy(cx);
        let idle = busy.is_none();
        let mut row = ui::row(theme, "vault-commit-key", fl!("settings-vault-commit"));
        if !CommitKeys::managed(cx) {
            return vec![row.description(fl!("settings-vault-commit-elsewhere"))];
        }
        if let Some(error) = CommitKeys::error(cx) {
            row = row.dot(theme.ink(theme.palette[1])).description(fl!(
                "settings-vault-commit-failed",
                error = crate::notifications::safe_text(&error, 200)
            ));
        }
        let Some(public) = CommitKeys::public(cx) else {
            if CommitKeys::error(cx).is_none() {
                row = row.description(fl!("settings-vault-commit-description"));
            }
            let label = if idle {
                fl!("settings-vault-commit-create")
            } else {
                fl!("settings-vault-working")
            };
            let create = ui::primary_button(theme, "vault-commit-create", label, idle)
                .when(idle, |button| {
                    button.on_click(cx.listener(|_, _, _, cx| CommitKeys::create(cx)))
                });
            let mut rows = vec![row.control(create)];
            rows.extend(self.commit_key_computers(cx));
            return rows;
        };

        let confirm = self.vault.commit_confirm.as_ref();
        let replace = match (busy, confirm) {
            (Some(Busy::Creating), _) => fl!("settings-vault-working"),
            (_, Some(Confirm::Replace)) => fl!("settings-vault-commit-replace-confirm"),
            _ => fl!("settings-vault-commit-replace"),
        };
        let remove = match (busy, confirm) {
            (Some(Busy::Removing), _) => fl!("settings-vault-working"),
            (_, Some(Confirm::Remove)) => fl!("settings-vault-commit-remove-confirm"),
            _ => fl!("settings-vault-commit-remove"),
        };
        if CommitKeys::error(cx).is_none() {
            row = row
                .dot(theme.ink(theme.palette[2]))
                .description(fl!("settings-vault-commit-on"));
        }
        row = row
            .control(
                ui::button(theme, "vault-commit-replace", replace, idle).when(idle, |button| {
                    button.on_click(cx.listener(|this, _, _, cx| {
                        this.commit_key_confirm(Confirm::Replace, cx);
                    }))
                }),
            )
            .control(
                ui::button(theme, "vault-commit-remove", remove, idle).when(idle, |button| {
                    button.on_click(cx.listener(|this, _, _, cx| {
                        this.commit_key_confirm(Confirm::Remove, cx);
                    }))
                }),
            );

        let copy = if self.vault.commit_copied {
            fl!("settings-vault-commit-copied")
        } else {
            fl!("settings-vault-commit-copy")
        };
        let copied = public.clone();
        let github = ui::row(
            theme,
            "vault-commit-github",
            fl!("settings-vault-commit-github"),
        )
        .description(fl!("settings-vault-commit-github-description"))
        .control(
            ui::button(theme, "vault-commit-copy", copy, true).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    this.vault.commit_copied = true;
                    cx.notify();
                },
            )),
        )
        .control(
            ui::primary_button(
                theme,
                "vault-commit-open-github",
                fl!("settings-vault-commit-open-github"),
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(public.clone()));
                this.vault.commit_copied = true;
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
            fl!("settings-vault-commit-checking")
        } else {
            fl!("settings-vault-commit-check")
        };
        let kept = computers.iter().filter(|computer| computer.kept).count();
        let head = ui::row(
            theme,
            "vault-commit-computers",
            fl!("settings-vault-commit-computers"),
        )
        .description(fl!("settings-vault-commit-computers-count", count = kept))
        .control(
            ui::button(theme, "vault-commit-check", check, !asking).when(!asking, |button| {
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
            fl!("settings-vault-commit-here", name = name)
        } else {
            name
        };
        let color = match state {
            State::Holds => theme.palette[2],
            _ if computer.kept => theme.palette[3],
            _ => theme.palette[8],
        };
        let mut row = ui::row(theme, format!("vault-commit-on-{id}"), title)
            .dot(theme.ink(color))
            .description(state_line(computer));
        let idle = !CommitKeys::asking(cx, id);
        let copy = match state {
            State::Other => Some(fl!("settings-vault-commit-use-this")),
            State::New | State::Removed => Some(fl!("settings-vault-commit-copy-here")),
            _ => None,
        };
        if let Some(label) = copy.filter(|_| made) {
            let to = id.clone();
            let button = ui::button(theme, format!("vault-commit-copy-to-{id}"), label, idle);
            row = row.control(button.when(idle, |button| {
                button.on_click(cx.listener(move |_, _, _, cx| CommitKeys::copy_to(cx, &to)))
            }));
        }
        if *state == State::Left {
            let ask = Confirm::Forget(id.clone());
            let label = if self.vault.commit_confirm.as_ref() == Some(&ask) {
                fl!("settings-vault-commit-forget-confirm")
            } else {
                fl!("settings-vault-commit-forget")
            };
            let button = ui::button(theme, format!("vault-commit-forget-{id}"), label, true);
            row = row.control(button.on_click(cx.listener(move |this, _, _, cx| {
                this.commit_key_confirm(ask.clone(), cx);
            })));
        } else if computer.kept || *state == State::Other {
            let from = id.clone();
            let label = if idle {
                fl!("settings-vault-commit-remove")
            } else {
                fl!("settings-vault-working")
            };
            let button = ui::button(theme, format!("vault-commit-remove-from-{id}"), label, idle);
            row = row.control(button.when(idle, |button| {
                button.on_click(cx.listener(move |_, _, _, cx| CommitKeys::remove_from(cx, &from)))
            }));
        }
        row
    }
}
