//! The new worktree form's base: the commit the new branch starts from.
//! `HEAD` comes first and is chosen by default, then every local branch by
//! name, each with its commit's short hash. A creation from the form sends
//! the full hash shown, so the checkout starts there even if the branch moves
//! or is deleted before Git runs. Nothing is fetched.

use super::{Page, WorkspaceAction, worktree_source::Tab};
use crate::{
    SheprdWindow,
    config::corners,
    i18n::{Localize, fl},
    repo_items::{self, Bases, Commit, Tip},
};
use gpui::{prelude::*, *};

/// Rows the open list shows before it scrolls.
const VISIBLE_ROWS: usize = 8;

/// The form's base dropdown and the listing behind it.
pub(crate) struct BasePicker {
    bases: Option<Bases>,
    /// Why the branches could not be listed, shown under the dropdown.
    unavailable: Option<String>,
    /// The branch chosen with the commit it showed; `None` is `HEAD`.
    chosen: Option<Tip>,
    /// The branch a linked checkout, created through its main checkout,
    /// starts from: its `HEAD` is that branch, not the main checkout's.
    linked: Option<String>,
    /// A branch a command asked for, chosen once the listing arrives.
    wanted: Option<String>,
    open: bool,
    /// The row the keyboard is on while the list is open; 0 is `HEAD`.
    highlighted: usize,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Dropping the dialog drops the listing, so a late answer has nowhere
    /// to land.
    task: Option<Task<()>>,
}

impl BasePicker {
    pub(super) fn new(linked: Option<String>, cx: &mut App) -> Self {
        Self {
            bases: None,
            unavailable: None,
            chosen: None,
            linked,
            wanted: None,
            open: false,
            highlighted: 0,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            task: None,
        }
    }

    pub(super) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// The branch `HEAD` names, if any, and its commit, once listed.
    fn head(&self) -> (Option<&str>, Option<&Commit>) {
        let bases = self.bases.as_ref();
        match self.linked.as_deref() {
            Some(branch) => (
                Some(branch),
                bases
                    .and_then(|bases| bases.branches.iter().find(|tip| tip.name == branch))
                    .map(|tip| &tip.commit),
            ),
            None => (
                bases.and_then(|bases| bases.head_branch.as_deref()),
                bases.and_then(|bases| bases.head.as_ref()),
            ),
        }
    }

    /// The commit a creation from the form starts at.
    pub(crate) fn commit(&self) -> Option<&Commit> {
        match &self.chosen {
            Some(tip) => Some(&tip.commit),
            None => self.head().1,
        }
    }

    fn head_label(&self) -> String {
        match self.head().0 {
            Some(branch) => fl!("worktree-base-head", branch = branch),
            None => "HEAD".to_owned(), // i18n: data
        }
    }

    /// The chosen row's name.
    pub(crate) fn label(&self) -> String {
        self.chosen
            .as_ref()
            .map_or_else(|| self.head_label(), |tip| tip.name.clone())
    }

    fn branches(&self) -> &[Tip] {
        self.bases
            .as_ref()
            .map_or(&[], |bases| bases.branches.as_slice())
    }

    fn rows(&self) -> usize {
        1 + self.branches().len()
    }

    /// Row `row`'s name and commit; row 0 is `HEAD`.
    fn row(&self, row: usize) -> Option<(String, Option<&Commit>)> {
        match row.checked_sub(1) {
            None => Some((self.head_label(), self.head().1)),
            Some(index) => self
                .branches()
                .get(index)
                .map(|tip| (tip.name.clone(), Some(&tip.commit))),
        }
    }

    fn chosen_row(&self) -> usize {
        self.chosen
            .as_ref()
            .and_then(|chosen| {
                self.branches()
                    .iter()
                    .position(|tip| tip.name == chosen.name)
            })
            .map_or(0, |index| index + 1)
    }

    /// Whether `branch` is a local branch already, which Git checks out as it
    /// is, without a base.
    pub(crate) fn exists(&self, branch: &str) -> bool {
        self.branches().iter().any(|tip| tip.name == branch)
    }

    /// Ask for `branch`, or `HEAD`, to be chosen once the listing has it.
    pub(crate) fn want(&mut self, branch: String) {
        self.wanted = Some(branch);
        if self.bases.is_some() {
            self.apply_wanted();
        }
    }

    /// Choose the branch a command asked for. A name the listing lacks keeps
    /// `HEAD` and is returned, to be reported.
    fn apply_wanted(&mut self) -> Option<String> {
        let wanted = self.wanted.take()?;
        if wanted == "HEAD" {
            self.chosen = None;
            return None;
        }
        match self.branches().iter().find(|tip| tip.name == wanted) {
            Some(tip) => {
                self.chosen = Some(tip.clone());
                None
            }
            None => Some(wanted),
        }
    }

    /// Take a fresh listing. A chosen branch shows, and creates from, its
    /// new commit; one that is gone keeps the commit it showed. A failed
    /// reread keeps the listing already shown. Returns a branch a command
    /// asked for that the listing lacks.
    pub(crate) fn listed(&mut self, result: crate::Result<Bases>) -> Option<String> {
        match result {
            Ok(bases) => {
                if let Some(chosen) = &mut self.chosen
                    && let Some(tip) = bases.branches.iter().find(|tip| tip.name == chosen.name)
                {
                    chosen.commit = tip.commit.clone();
                }
                self.bases = Some(bases);
                self.unavailable = None;
                self.highlighted = self.chosen_row();
                self.apply_wanted()
            }
            Err(error) => {
                tracing::warn!(%error, "Could not list the bases for a new worktree");
                if self.bases.is_none() {
                    self.unavailable = Some(error.localize());
                }
                None
            }
        }
    }

    fn choose(&mut self, row: usize) {
        if row == 0 {
            self.chosen = None;
        } else if let Some(tip) = self.branches().get(row - 1) {
            self.chosen = Some(tip.clone());
        }
        self.open = false;
    }
}

impl SheprdWindow {
    /// Read the bases on the selected host off the UI thread.
    pub(super) fn list_worktree_bases(&mut self, cx: &mut Context<Self>) {
        let input = self.branch_repository_input();
        let kept = self.kept_checkout().is_some();
        let base = self
            .menu
            .target
            .as_ref()
            .map_or("HEAD", |target| target.base_label())
            .to_owned();
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let endpoint = self.menu.endpoint_target;
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        let input = match input {
            Ok(input) => input,
            Err(error) => {
                let remote_herdr_1 = !kept
                    && matches!(
                        error,
                        crate::Error::GitHub(sheprd_github::Error::PullRequest(
                            sheprd_github::pull_request::Error::UntrustedEndpoint
                        ))
                    );
                source.base.unavailable = Some(if remote_herdr_1 {
                    fl!("worktree-base-remote-herdr-1", base = base)
                } else {
                    error.localize()
                });
                return;
            }
        };
        let work = cx.background_executor().spawn(async move {
            repo_items::list_bases_on(&target, &input, &std::sync::atomic::AtomicBool::new(false))
        });
        let request = source.search.entity_id();
        source.base.task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.menu.endpoint_target != endpoint {
                    return;
                }
                let Some(source) = this
                    .menu
                    .worktree
                    .as_mut()
                    .filter(|source| source.search.entity_id() == request)
                else {
                    return;
                };
                if let Some(missing) = source.base.listed(result) {
                    this.menu.error = Some(fl!("worktree-base-missing", branch = missing));
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn worktree_base_focused(&self, window: &Window) -> bool {
        self.menu.page == Some(Page::Dialog(WorkspaceAction::NewWorktree))
            && self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.base.focus.is_focused(window))
    }

    /// Why the dropdown is disabled, said under it; `None` while it works.
    pub(super) fn worktree_base_note(&self) -> Option<String> {
        let picker = &self.menu.worktree.as_ref()?.base;
        if let Some(unavailable) = &picker.unavailable {
            return Some(unavailable.clone());
        }
        let branch = self.menu.input.as_ref()?.text.trim();
        picker
            .exists(branch)
            .then(|| fl!("worktree-base-branch-exists", branch = branch))
    }

    /// The full commit a creation from the branch form starts at. A picked
    /// row of a listing tab keeps its own base.
    pub(in crate::menu) fn form_base(&self) -> Option<String> {
        let source = self
            .menu
            .worktree
            .as_ref()
            .filter(|source| source.tab == Tab::New)?;
        source
            .base
            .commit()
            .map(|commit| commit.as_str().to_owned())
    }

    /// The base the form names, for the line saying where it creates.
    pub(in crate::menu) fn form_base_label(&self) -> Option<String> {
        Some(self.menu.worktree.as_ref()?.base.label())
    }

    fn toggle_worktree_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree_base_note().is_some() || self.menu.creation.is_some() {
            return;
        }
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        let picker = &mut source.base;
        window.focus(&picker.focus, cx);
        picker.open = !picker.open;
        if picker.open {
            picker.highlighted = picker.chosen_row();
            picker
                .scroll
                .scroll_to_item(picker.highlighted, ScrollStrategy::Center);
            // Opening reads the branches again, so the hashes shown are current.
            self.list_worktree_bases(cx);
        }
        cx.notify();
    }

    fn choose_worktree_base(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(source) = &mut self.menu.worktree {
            source.base.choose(row);
            window.focus(&source.base.focus, cx);
            cx.notify();
        }
    }

    /// Keys while the dropdown has focus. Space opens or closes it, the
    /// arrows open it and move through it, Enter picks, Escape closes it.
    /// Enter and Escape on the closed dropdown are the dialog's. Everything
    /// else is consumed, so it never types into the branch.
    pub(super) fn worktree_base_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let disabled = self.worktree_base_note().is_some() || self.menu.creation.is_some();
        let Some(picker) = self.menu.worktree.as_mut().map(|source| &mut source.base) else {
            return false;
        };
        let open = picker.open && !disabled;
        match key {
            "enter" | "escape" if !open => false,
            "space" if !disabled => {
                self.toggle_worktree_base(window, cx);
                true
            }
            "up" | "down" if !disabled && !open => {
                self.toggle_worktree_base(window, cx);
                true
            }
            "up" | "down" if open => {
                let rows = picker.rows();
                picker.highlighted = if key == "up" {
                    (picker.highlighted + rows - 1) % rows
                } else {
                    (picker.highlighted + 1) % rows
                };
                picker
                    .scroll
                    .scroll_to_item(picker.highlighted, ScrollStrategy::Center);
                cx.notify();
                true
            }
            "enter" => {
                let row = picker.highlighted;
                self.choose_worktree_base(row, window, cx);
                true
            }
            "escape" => {
                picker.open = false;
                cx.notify();
                true
            }
            _ => true,
        }
    }

    /// The dropdown, its list while open, and why it is disabled.
    pub(super) fn render_worktree_base(&self, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = self.menu.worktree.as_ref().map(|source| &source.base) else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let note = self.worktree_base_note();
        let enabled = !busy && note.is_none();
        let open = enabled && picker.open;
        let hover = theme.active;
        let field = div()
            .id("worktree-base")
            .debug_selector(|| "worktree-base".into())
            .track_focus(&picker.focus)
            .role(Role::Button)
            .aria_label(fl!("workspace-dialog-base"))
            .aria_value(SharedString::from(picker.label()))
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .focus(|field| field.border_color(rgb(theme.primary())))
            .when(!enabled, |field| field.opacity(0.45))
            .when(enabled, |field| {
                field
                    .cursor_pointer()
                    .hover(move |field| field.bg(rgb(hover)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_worktree_base(window, cx);
                    }))
            })
            .child(div().flex_1().min_w_0().truncate().child(picker.label()))
            .child(self.render_base_hash(picker.commit()))
            .child(
                svg()
                    .path(if open {
                        "icons/chevron-up.svg"
                    } else {
                        "icons/chevron-down.svg"
                    })
                    .size(px(12.))
                    .flex_none()
                    .text_color(rgb(theme.muted)),
            );
        let row_height = self.config.ui.line_height() + 8.;
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(field)
            .when(open, |column| {
                let rows = picker.rows();
                column.child(
                    div()
                        .id("worktree-base-list")
                        .debug_selector(|| "worktree-base-list".into())
                        .role(Role::RadioGroup)
                        .aria_label(fl!("workspace-dialog-base"))
                        .h(px(row_height * rows.min(VISIBLE_ROWS) as f32 + 8.))
                        .p(px(4.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .child(
                            uniform_list(
                                "worktree-base-rows",
                                rows,
                                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                    range
                                        .map(|row| this.render_base_row(row, row_height, cx))
                                        .collect()
                                }),
                            )
                            .track_scroll(&picker.scroll)
                            .size_full(),
                        ),
                )
            })
            .children(note.map(|note| {
                div()
                    .debug_selector(|| "worktree-base-note".into())
                    .text_color(rgb(theme.subtext()))
                    .child(note)
            }))
            .into_any_element()
    }

    /// A commit's short hash in the terminal's monospace face.
    fn render_base_hash(&self, commit: Option<&Commit>) -> Div {
        div()
            .flex_none()
            .font_family(self.config.terminal.family.clone())
            .text_color(rgb(self.theme.muted))
            .children(commit.map(|commit| commit.short().to_owned()))
    }

    fn render_base_row(&self, row: usize, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = self.menu.worktree.as_ref().map(|source| &source.base) else {
            return div().into_any_element();
        };
        let Some((label, commit)) = picker.row(row) else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let hover = theme.active;
        let chosen = row == picker.chosen_row();
        div()
            .id(("worktree-base-row", row))
            .debug_selector(move || format!("worktree-base-row-{row}"))
            .role(Role::RadioButton)
            .aria_label(label.clone())
            .aria_toggled(if chosen {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(height))
            .px(px(8.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .when(row == picker.highlighted, |row| row.bg(rgb(theme.active)))
            .when(chosen, |row| row.text_color(rgb(theme.primary())))
            .hover(move |row| row.bg(rgb(hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.choose_worktree_base(row, window, cx);
            }))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(self.render_base_hash(commit))
            .into_any_element()
    }
}
