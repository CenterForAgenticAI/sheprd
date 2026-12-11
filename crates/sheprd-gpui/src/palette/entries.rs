// i18n: migrated
//! Building and refreshing the command palette's candidate entries from live
//! endpoints, kept workspaces, core sessions, native/configured commands,
//! mods, automations, and local projects.

use super::{
    Action, Entry, Palette, ProjectOperation, Selection, Source, deck, frecency,
    go_to::{self, go_to_entries, kept_go_to_entries, note_entries},
    projects,
};
use crate::{
    SheprdWindow,
    controls::{COMMANDS, Command},
    i18n::fl,
    keymap::Reach,
};
use gpui::{App, Context, Window};
use std::sync::Arc;

impl SheprdWindow {
    fn palette_sources(&self) -> Vec<Source> {
        std::iter::once(self.selected_endpoint)
            .chain((0..self.endpoints.len()).filter(|index| *index != self.selected_endpoint))
            .map(|index| {
                let endpoint = &self.endpoints[index];
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                Source {
                    endpoint: endpoint.id.clone(),
                    generation: endpoint.generation,
                    enabled: endpoint.enabled && live.status.is_connected(),
                    snapshot: live.snapshot.clone(),
                }
            })
            .collect()
    }

    /// Rebuilds the entries; the caller ranks them once the palette is back
    /// in the menu.
    pub(super) fn prepare_palette_entries(
        &self,
        palette: &mut Palette,
        notes: Option<&crate::worktree_notes::Notes>,
        cx: &App,
    ) {
        let mut entries = Vec::new();
        let sources = self.palette_sources();
        if let Some(notes) = notes {
            note_entries(notes, &sources, &self.endpoints, &mut entries);
        }
        for source in &sources {
            let Some(snapshot) = source.snapshot.as_ref().filter(|_| source.enabled) else {
                continue;
            };
            let host = self
                .endpoints
                .iter()
                .find(|endpoint| endpoint.id == source.endpoint)
                .map(|endpoint| endpoint.label.as_str());
            go_to_entries(&source.endpoint, host, snapshot, &mut entries);
        }
        // The kept workspaces of this computer and of each saved host,
        // whichever host is shown.
        let remote = self
            .endpoints
            .iter()
            .enumerate()
            .filter(|(_, endpoint)| endpoint.connection.target.is_remote())
            .map(|(index, _)| index);
        for index in self.core_host().into_iter().chain(remote) {
            let Some(core) = self.sessions(index).core else {
                continue;
            };
            let endpoint = &self.endpoints[index];
            let host = (self.endpoints.len() > 1).then_some(endpoint.label.as_str());
            kept_go_to_entries(&endpoint.id, host, &core, &mut entries);
        }
        // Their rows nest under rows of their own: counted from here.
        let core = self.core_palette_entries(cx);
        let core_rows = go_to::core_rows(&core);
        let base = entries.len();
        entries.extend(core.into_iter().map(|mut entry| {
            entry.parent = entry.parent.map(|parent| parent + base);
            entry
        }));
        entries.extend(
            COMMANDS
                .iter()
                .filter(|info| !matches!(info.command, Command::Palette | Command::ResumePalette))
                .filter(|info| match info.command {
                    Command::ClearPane => {
                        self.live.supports_pane_clear || palette.core_view.is_some()
                    }
                    Command::EditScrollback => {
                        self.live.supports_edit_scrollback || palette.core_view.is_some()
                    }
                    Command::ToggleMenuBar => crate::menus::IN_WINDOW,
                    Command::OpenMachine | Command::NewMachine => {
                        cfg!(any(target_os = "macos", target_os = "linux"))
                    }
                    Command::TryDemo => !crate::demo::active(),
                    Command::DemoJournal => crate::demo::active(),
                    Command::TakeTour => self.config.features.onboarding_tour,
                    _ => true,
                })
                .map(|info| {
                    // A translated name still answers to its English one.
                    let label = crate::i18n::command(info);
                    let english = crate::i18n::command_english(info);
                    Entry::with_keywords(
                        label.clone(),
                        self.keymap().primary(info.command).into(),
                        fl!("palette-badge-command"),
                        Action::Native(info.command),
                        None,
                        if english == label { "" } else { &english },
                    )
                }),
        );
        if let Some(snapshot) = self
            .live
            .snapshot
            .as_ref()
            .filter(|_| self.live.status.is_connected())
        {
            let bindings = self.keymap().custom_bindings(&snapshot.commands);
            entries.extend(
                snapshot
                    .commands
                    .iter()
                    .zip(bindings)
                    .map(|(command, bindings)| {
                        let bindings: Vec<_> = bindings
                            .into_iter()
                            .filter(|binding| binding.reach == Reach::Runs)
                            .map(|binding| binding.label)
                            .collect();
                        let host = &self.endpoints[self.selected_endpoint].label;
                        let workspace = palette
                            .target
                            .as_ref()
                            .and_then(|target| target.workspace.as_deref())
                            .and_then(|id| {
                                snapshot
                                    .workspaces
                                    .iter()
                                    .find(|workspace| workspace.workspace_id == id)
                            })
                            .map(|workspace| workspace.label.as_str());
                        let context = [Some(host.as_str()), workspace]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join("  ");
                        let detail = if bindings.is_empty() {
                            context
                        } else {
                            format!("{context}  {}", bindings.join(", "))
                        };
                        Entry::new(
                            command
                                .description
                                .as_ref()
                                .filter(|text| !text.trim().is_empty())
                                .unwrap_or(&command.command_id)
                                .clone(),
                            detail,
                            fl!("palette-badge-herdr-command"),
                            Action::Configured(command.command_id.clone(), command.action),
                            None,
                        )
                    }),
            );
        }
        entries.extend(self.mod_palette_entries());
        entries.extend(self.automation_palette_entries(cx));
        entries.extend(palette.projects.projects.iter().map(|project| {
            let mut entry = Entry::new(
                project.label.clone(),
                fl!(
                    "palette-projects-local",
                    path = project.path.display().to_string()
                ),
                fl!("palette-badge-project"),
                Action::Project(project.clone()),
                None,
            );
            entry.frecency = Some(frecency::Key::Project {
                path: project.path.clone(),
            });
            entry
        }));
        for entry in &mut entries {
            entry.boost = palette.boosts.of(entry.frecency.as_ref());
        }
        self.enrich_palette_entries(&mut entries, &palette.answered, cx);
        palette.project_chips = deck::project_chips(&entries);
        palette.chat_revisions = self.palette_chat_revisions();
        palette.base = entries.clone().into();
        palette.rebuild_pending(&self.config.palette.project_roots);
        palette.sources = sources;
        palette.keymap = self.keymap().clone();
        palette.supports_clear = self.live.supports_pane_clear;
        palette.supports_edit_scrollback = self.live.supports_edit_scrollback;
        palette.onboarding_tour = self.config.features.onboarding_tour;
        palette.core_rows = core_rows;
        palette.pulls_revision = self.menu.pr_cache.revision();
        palette.notes_revision = notes.map(crate::worktree_notes::Notes::revision);
    }

    pub(crate) fn refresh_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_palette_project(window, cx);
        let Some(palette) = self.menu.palette.as_ref() else {
            return;
        };
        if palette.configuration != self.config.palette {
            if let Some(mut palette) = self.menu.palette.take() {
                palette.project_task = None;
                if matches!(
                    palette.project_operation,
                    ProjectOperation::Validating { .. }
                ) {
                    palette.project_operation = ProjectOperation::Idle;
                }
                palette._scan = projects::Cancellation::default();
                palette.configuration = self.config.palette.clone();
                palette.projects = projects::Collection::default();
                palette.loading_projects = !self.config.palette.project_roots.is_empty();
                self.prepare_palette_entries(
                    &mut palette,
                    crate::worktree_notes::Notes::of(cx),
                    cx,
                );
                self.menu.palette = Some(palette);
                self.rank_palette(Selection::Keep, cx);
                self.load_palette_projects(window, cx);
                cx.notify();
            }
            return;
        }
        let sources = self.palette_sources();
        let notes = crate::worktree_notes::Notes::of(cx);
        let changed = palette.notes_revision != notes.map(crate::worktree_notes::Notes::revision)
            || palette.pulls_revision != self.menu.pr_cache.revision()
            || palette.keymap != *self.keymap()
            || palette.supports_clear != self.live.supports_pane_clear
            || palette.supports_edit_scrollback != self.live.supports_edit_scrollback
            || palette.onboarding_tour != self.config.features.onboarding_tour
            || go_to::core_rows(&self.core_palette_entries(cx)) != palette.core_rows
            || self.palette_chat_revisions() != palette.chat_revisions
            || sources.len() != palette.sources.len()
            || sources.iter().zip(&palette.sources).any(|(a, b)| {
                a.endpoint != b.endpoint
                    || a.generation != b.generation
                    || a.enabled != b.enabled
                    || match (&a.snapshot, &b.snapshot) {
                        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                        (None, None) => false,
                        _ => true,
                    }
            });
        if changed && let Some(mut palette) = self.menu.palette.take() {
            self.prepare_palette_entries(&mut palette, notes, cx);
            self.menu.palette = Some(palette);
            self.rank_palette(Selection::Keep, cx);
        } else if let Some(palette) = &mut self.menu.palette
            && palette.tick_time(crate::chat::now_ms() / 1000)
        {
            cx.notify();
        }
    }
}
