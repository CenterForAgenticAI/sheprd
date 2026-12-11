//! Droplet drag and drop: the pinned sidebar shelf, active context
//! extraction for the Command Palette and single-click runs, and row drop
//! targets in the Automations section. The drawer beside the Automations
//! activity-bar icon lives in [`drawer`].

mod drawer;

pub(crate) use drawer::DropletDrag;

use super::{
    Action, Machine,
    dispatch::{ContextItem, MatchedAutomation, match_automations},
};
use crate::{
    SheprdWindow, config::corners, i18n::fl, notifications::safe_text, sidebar::ActivityPanel,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_automation::report::ScriptState;

/// Internal GPUI drag payload carried when dragging spaces, tabs/panes, PRs,
/// or issues onto a droplet shelf chip, drawer card, or automation row.
#[derive(Clone, Debug)]
pub(crate) struct DraggedDroplet {
    pub(crate) machine: Machine,
    pub(crate) label: String,
    pub(crate) items: Vec<ContextItem>,
}

/// Floating pill drawn under the pointer while dragging a droplet item.
pub(crate) struct DropletDragChip {
    label: String,
}

impl DropletDragChip {
    pub(crate) fn new(label: String) -> Self {
        Self { label }
    }
}

impl Render for DropletDragChip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .bg(rgb(0x1f2430))
            .border_1()
            .border_color(rgb(0x6366f1))
            .text_color(rgb(0xf8fafc))
            .text_size(px(12.))
            .shadow_md()
            .child(safe_text(&self.label, 48))
    }
}

impl SheprdWindow {
    /// Captures the user's current context for one-click droplets, the Command
    /// Palette, and `sheprd automation run --selection`:
    /// 1. Selected/open Orchestrator PR or Issue when viewing Pull Requests / Issues / Tasks;
    /// 2. Multi-selected sidebar spaces (Herdr 1 and Herdr 2), if any;
    /// 3. Focused native chat pane, if any;
    /// 4. Focused workspace/space (Herdr 1 or Herdr 2).
    pub(crate) fn active_automation_context(
        &self,
        cx: &App,
    ) -> Option<(Machine, Vec<ContextItem>)> {
        if matches!(
            self.activity.panel,
            ActivityPanel::PullRequests | ActivityPanel::Issues | ActivityPanel::Tasks
        ) && let Some(view) = self
            .activity
            .section_view
            .and_then(|id| self.orchestrator_view(id))
            && let Some((machine, item)) = view.read(cx).active_automation_item()
        {
            return Some((machine, vec![item]));
        }
        if let Some(selected) = self.selected_spaces_context(cx) {
            return Some(selected);
        }
        if let Some(chat) = self.focused_chat_context() {
            return Some(chat);
        }
        self.focused_space_context(cx)
    }

    /// Context items for multi-selected sidebar spaces (both Herdr 1 and Herdr 2).
    pub(crate) fn selected_spaces_context(&self, cx: &App) -> Option<(Machine, Vec<ContextItem>)> {
        let endpoint = self.space_selection.endpoint()?;
        let index = self.endpoints.iter().position(|host| host.id == endpoint)?;
        let machine = Machine::of(&self.endpoints[index].connection.target)?;
        let picked = self.space_selection.listed(&self.listed_spaces(index, cx));
        let sessions = self.sidebar_sessions(index, cx);
        let merged = sessions.merged();
        let mut items = Vec::new();
        for id in picked {
            let Some(space) = merged
                .workspaces
                .iter()
                .find(|space| space.id == id && !self.is_closed_project_row(endpoint, &id, cx))
            else {
                continue;
            };
            items.push(ContextItem::Space {
                id: Some(space.id.clone()),
                path: space.cwd.clone(),
                name: space.label.clone(),
                branch: space.branch.clone(),
                repo: (!space.cwd.is_empty()).then(|| space.cwd.clone()),
                keeper: space.keeper,
                pr: None,
                pane: None,
            });
        }
        (!items.is_empty()).then_some((machine, items))
    }

    fn focused_chat_context(&self) -> Option<(Machine, Vec<ContextItem>)> {
        let pane_id = self
            .live
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.focused_pane_id.as_deref())?;
        let chat = self.chats.pane(pane_id)?;
        let machine = super::chat_runs::machine_of(&chat.target.route)?;
        let cwd = chat
            .session
            .transcript()
            .session
            .as_ref()
            .and_then(|session| session.cwd.as_deref())
            .map(str::to_owned);
        let pr = chat
            .session
            .transcript()
            .worked_pull_requests()
            .next_back()
            .map(|pr| (pr.repo.clone(), pr.number));
        Some((
            machine,
            vec![ContextItem::Pane {
                id: super::chat_runs::automate_pane(&chat.target),
                cwd: cwd.clone(),
                branch: None,
                repo: cwd,
                space_id: None,
                space_name: None,
                pr,
            }],
        ))
    }

    /// Context item for the single workspace/space currently focused in the sidebar.
    pub(crate) fn focused_space_context(&self, cx: &App) -> Option<(Machine, Vec<ContextItem>)> {
        let index = self.selected_endpoint;
        let endpoint = self.endpoints.get(index)?;
        let machine = Machine::of(&endpoint.connection.target)?;
        let sessions = self.sidebar_sessions(index, cx);
        let merged = sessions.merged();
        let ws = merged
            .focused
            .as_deref()
            .and_then(|id| merged.workspaces.iter().find(|ws| ws.id == id))
            .or_else(|| merged.workspaces.first())?;
        Some((
            machine,
            vec![ContextItem::Space {
                id: Some(ws.id.clone()),
                path: ws.cwd.clone(),
                name: ws.label.clone(),
                branch: ws.branch.clone(),
                repo: (!ws.cwd.is_empty()).then(|| ws.cwd.clone()),
                keeper: ws.keeper,
                pr: None,
                pane: None,
            }],
        ))
    }

    /// Context item for a specific workspace row `(endpoint_id, workspace_id)`
    /// (used by single-space context menus and dragging a space row).
    pub(crate) fn space_item_context(
        &self,
        endpoint_id: &str,
        workspace_id: &str,
        cx: &App,
    ) -> Option<(Machine, ContextItem)> {
        let index = self.endpoints.iter().position(|e| e.id == endpoint_id)?;
        let machine = Machine::of(&self.endpoints[index].connection.target)?;
        let sessions = self.sidebar_sessions(index, cx);
        let merged = sessions.merged();
        let ws = merged.workspaces.iter().find(|ws| ws.id == workspace_id)?;
        Some((
            machine,
            ContextItem::Space {
                id: Some(ws.id.clone()),
                path: ws.cwd.clone(),
                name: ws.label.clone(),
                branch: ws.branch.clone(),
                repo: (!ws.cwd.is_empty()).then(|| ws.cwd.clone()),
                keeper: ws.keeper,
                pr: None,
                pane: None,
            },
        ))
    }

    /// Converts OS dropped file paths into local `ContextItem::File` items,
    /// attaching enclosing open space metadata when a local space matches.
    pub(crate) fn external_paths_context(
        &self,
        paths: &ExternalPaths,
        cx: &App,
    ) -> Vec<ContextItem> {
        let local_spaces: Vec<(String, String)> = self
            .endpoints
            .iter()
            .position(|e| e.id == crate::endpoint::LOCAL)
            .map(|index| {
                self.sidebar_sessions(index, cx)
                    .merged()
                    .workspaces
                    .iter()
                    .filter(|ws| !ws.cwd.is_empty())
                    .map(|ws| (ws.id.clone(), ws.cwd.clone()))
                    .collect()
            })
            .unwrap_or_default();
        paths
            .paths()
            .iter()
            .map(|path| {
                let path_str = path.to_string_lossy().into_owned();
                let enclosing = local_spaces
                    .iter()
                    .filter(|(_, cwd)| {
                        let root = cwd.trim_end_matches('/');
                        !root.is_empty()
                            && (path_str == root || path_str.starts_with(&format!("{root}/")))
                    })
                    .max_by_key(|(_, cwd)| cwd.len());
                ContextItem::File {
                    path: path_str,
                    space_id: enclosing.map(|(id, _)| id.clone()),
                    space_path: enclosing.map(|(_, cwd)| cwd.clone()),
                    repo: enclosing.map(|(_, cwd)| cwd.clone()),
                }
            })
            .collect()
    }

    /// Runs a matched automation on `machine` and flashes a confirmation.
    pub(crate) fn run_matched_automation(
        &mut self,
        machine: &Machine,
        matched: &MatchedAutomation,
        cx: &mut Context<Self>,
    ) {
        if matched.running {
            return;
        }
        self.automation_action(
            machine,
            Action::RunNow {
                path: matched.path.clone(),
                trigger: Some(matched.trigger.clone()),
                input: matched.input.clone(),
            },
            cx,
        );
        self.show_flash(
            Flash::success(format!("{} · {}", matched.title, matched.target_summary)),
            cx,
        );
    }

    /// Surface A: Compact Pinned Droplets Shelf at the bottom of the sidebar.
    /// Click a chip to run on the active context, or drag & drop files/spaces
    /// directly onto a chip.
    pub(crate) fn render_pinned_droplets_shelf(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.activity_panel_listed(ActivityPanel::Automations)
            || self.config.automations.pinned.is_empty()
        {
            return None;
        }
        let active_ctx = self.active_automation_context(cx);
        let drag_ctx = self
            .automations
            .droplet_drag
            .as_ref()
            .map(|d| (d.machine.clone(), d.items.clone()));
        let (machine, items) = drag_ctx
            .clone()
            .or(active_ctx)
            .unwrap_or_else(|| (Machine::Local, Vec::new()));
        let status = self.automations.host(&machine).and_then(|h| h.status())?;

        // Resolve pinned active scripts on this host.
        let pinned_scripts: Vec<_> = status
            .scripts
            .iter()
            .filter(|script| {
                script.state == ScriptState::Active
                    && self
                        .config
                        .automations
                        .is_pinned(&script.name, &script.path)
            })
            .collect();
        if pinned_scripts.is_empty() {
            return None;
        }
        let matched_all = match_automations(status, &items);
        let dragging = drag_ctx.is_some();
        let theme = &self.theme;
        let small = px((self.config.sidebar.size - 1.).max(9.));

        let mut chips = div().flex().flex_col().gap(px(4.));
        for (idx, script) in pinned_scripts.into_iter().enumerate() {
            let matched = matched_all.iter().find(|m| m.path == script.path).cloned();
            let title = script
                .triggers
                .first()
                .and_then(|t| t.title.clone())
                .unwrap_or_else(|| script.name.clone());
            let compatible = matched.is_some();
            let no_input_trigger = script
                .triggers
                .iter()
                .find(|t| t.for_each.is_none())
                .map(|t| t.name.clone().unwrap_or_else(|| (t.index + 1).to_string()));
            let clickable = compatible || no_input_trigger.is_some();
            let badge = matched
                .as_ref()
                .map(|m| m.target_summary.clone())
                .unwrap_or_default();
            let script_path = script.path.clone();
            let script_name = script.name.clone();
            let machine_click = machine.clone();
            let matched_click = matched.clone();
            let path_for_ext = script.path.clone();
            let path_for_int = script.path.clone();

            let primary_color = theme.primary();
            chips = chips.child(
                div()
                    .id(("pinned-droplet", idx))
                    .debug_selector(move || format!("pinned-droplet-{idx}"))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(corners::SMALL))
                    .border_1()
                    .border_color(rgb(if dragging && compatible {
                        primary_color
                    } else {
                        theme.active
                    }))
                    .bg(rgb(theme.surface))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .when(
                        (dragging && !compatible) || (!dragging && !clickable),
                        |el| el.opacity(0.45),
                    )
                    .when(clickable, |el| {
                        el.cursor_pointer().hover(|s| s.bg(rgb(theme.active)))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(matched) = &matched_click {
                            this.run_matched_automation(&machine_click, matched, cx);
                        } else if let Some(trigger) = &no_input_trigger {
                            this.automation_action(
                                &machine_click,
                                Action::RunNow {
                                    path: script_path.clone(),
                                    trigger: Some(trigger.clone()),
                                    input: None,
                                },
                                cx,
                            );
                            this.show_flash(Flash::success(script_name.clone()), cx);
                        } else {
                            this.show_flash(
                                Flash::hint(fl!("automations-droplets-none-compatible")),
                                cx,
                            );
                        }
                    }))
                    .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                        let items = this.external_paths_context(paths, cx);
                        this.clear_droplet_drag(cx);
                        this.drop_items_onto_script(
                            &Machine::Local,
                            &path_for_ext,
                            None,
                            &items,
                            cx,
                        );
                    }))
                    .on_drop(cx.listener(move |this, dragged: &DraggedDroplet, _, cx| {
                        this.clear_droplet_drag(cx);
                        this.drop_items_onto_script(
                            &dragged.machine,
                            &path_for_int,
                            None,
                            &dragged.items,
                            cx,
                        );
                    }))
                    .drag_over::<ExternalPaths>(move |style, _, _, _| {
                        style.border_color(rgb(primary_color))
                    })
                    .drag_over::<DraggedDroplet>(move |style, _, _, _| {
                        style.border_color(rgb(primary_color))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(small)
                            .child(safe_text(&title, 40)),
                    )
                    .when(!badge.is_empty(), |row| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(5.))
                                .py(px(1.))
                                .rounded(px(3.))
                                .bg(rgb(theme.background))
                                .text_size(px((self.config.sidebar.size - 2.).max(8.)))
                                .text_color(rgb(if compatible {
                                    theme.primary()
                                } else {
                                    theme.muted
                                }))
                                .child(safe_text(&badge, 24)),
                        )
                    }),
            );
        }

        Some(
            div()
                .debug_selector(|| "pinned-droplets-shelf".into())
                .flex_none()
                .px(px(10.))
                .py(px(8.))
                .border_t_1()
                .border_color(rgb(theme.active))
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px((self.config.sidebar.size - 2.).max(8.)))
                        .text_color(rgb(theme.muted))
                        .child(fl!("automations-droplets-heading"))
                        .child(if dragging {
                            fl!("automations-droplets-drop-hint")
                        } else {
                            fl!("automations-droplets-click-hint")
                        }),
                )
                .child(chips),
        )
    }

    /// Resolves `items` against the specific script (and optional `trigger`)
    /// at `script_path` on `machine` and executes it if compatible.
    pub(crate) fn drop_items_onto_script(
        &mut self,
        machine: &Machine,
        script_path: &str,
        trigger: Option<&str>,
        items: &[ContextItem],
        cx: &mut Context<Self>,
    ) {
        let matched = self
            .automations
            .host(machine)
            .and_then(|host| host.status())
            .and_then(|status| {
                match_automations(status, items)
                    .into_iter()
                    .find(|m| m.path == script_path && trigger.is_none_or(|t| m.trigger == t))
            });
        match matched {
            Some(matched) => self.run_matched_automation(machine, &matched, cx),
            None => self.show_flash(
                Flash::warning(fl!("automations-droplets-none-compatible")),
                cx,
            ),
        }
    }
}
