//! General > Automatic moves: whether agents may move their worktree to a less
//! busy computer, and to which ones. The person grants a computer here, or
//! when a card asks about it; no command does.
// i18n: migrated
use super::{SettingsWindow, ui};
use crate::{config::preferences::Preference, i18n::fl};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(super) fn render_auto_moves(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let settings = &self.config.teleport;
        let hosts = self.auto_move_hosts(cx);
        let count = hosts.len();
        let card = ui::card(theme)
            .child(
                ui::row(
                    theme,
                    "general-auto-moves",
                    fl!("settings-general-auto-moves"),
                )
                .description(fl!("settings-general-auto-moves-description"))
                .switch(self.preference_toggle(
                    "general-auto-moves-toggle",
                    settings.auto_moves,
                    Preference::TeleportAutoMoves(!settings.auto_moves),
                    cx,
                )),
            )
            .child(
                ui::row(
                    theme,
                    "general-auto-move-hosts",
                    fl!("settings-general-auto-move-hosts"),
                )
                .description(fl!("settings-general-auto-move-hosts-description"))
                .when(count == 0, ui::Row::last),
            )
            .children(hosts.into_iter().enumerate().map(|(index, (id, label))| {
                let allowed = settings.allows(&id);
                ui::row(theme, format!("general-auto-move-host-{id}"), label)
                    .when(!settings.answered(&id), |row| {
                        row.description(fl!("settings-general-auto-move-asks"))
                    })
                    .when(index + 1 == count, ui::Row::last)
                    .switch(self.preference_toggle(
                        format!("general-auto-move-host-{id}-toggle"),
                        allowed,
                        Preference::TeleportAutoMoveHost {
                            id,
                            allowed: !allowed,
                            known: settings.clone(),
                        },
                        cx,
                    ))
            }));
        div()
            .child(ui::section(
                theme,
                &fl!("settings-general-section-auto-moves"),
                None,
            ))
            .child(card)
    }

    /// The hosts to choose from, by endpoint ID and name: each one Teleport
    /// reaches, then those allowed before that are no longer saved, by their
    /// ID, so they can be taken out.
    fn auto_move_hosts(&self, cx: &App) -> Vec<(String, String)> {
        let settings = &self.config.teleport;
        let mut hosts: Vec<(String, String)> = Vec::new();
        if let Some(source) = self.source.upgrade() {
            for endpoint in &source.read(cx).endpoints {
                let target = &endpoint.connection.target;
                let reached = crate::dispatch::scriptable(target)
                    || crate::dispatch::scriptable_for(target, sheprd_session::Keeper::App);
                if reached || settings.allows(&endpoint.id) {
                    hosts.push((endpoint.id.clone(), endpoint.label.clone()));
                }
            }
        }
        for id in &settings.auto_move_allowed_hosts {
            if !hosts.iter().any(|(known, _)| known == id) {
                hosts.push((
                    id.clone(),
                    fl!("settings-general-auto-move-gone", id = id.as_str()),
                ));
            }
        }
        hosts
    }
}
