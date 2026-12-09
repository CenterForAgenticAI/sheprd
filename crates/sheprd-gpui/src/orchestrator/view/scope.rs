//! The Issues tab's scope tabs, above the list: the issues assigned to the
//! account reading each repository, those it opened, unassigned ones, and
//! everyone's. Until one is picked, the list opens on what is assigned to
//! the account, or on everyone's while nothing is. Without an account they
//! are hidden and everyone's issues are listed.

use super::{OrchestratorView, rows::ItemRow, rows::Tab};
use crate::{config::corners, i18n::fl, orchestrator::Item};
use gpui::{prelude::*, *};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Assigned,
    Opened,
    Unassigned,
    Everyone,
}

/// How many rows each scope holds, in [`Scope::ALL`]'s order.
pub(crate) type ScopeCounts = [usize; 4];

impl Scope {
    pub(crate) const ALL: [Self; 4] = [
        Self::Assigned,
        Self::Opened,
        Self::Unassigned,
        Self::Everyone,
    ];

    fn label(self) -> String {
        match self {
            Self::Assigned => fl!("orchestrator-scope-assigned"),
            Self::Opened => fl!("orchestrator-scope-opened"),
            Self::Unassigned => fl!("orchestrator-scope-unassigned"),
            Self::Everyone => fl!("orchestrator-scope-everyone"),
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|scope| *scope == self)
            .unwrap_or(0)
    }

    /// Whether `item` is in this scope for the account `login` reading it.
    /// `opened` answers who opened it where the forge tells people apart by
    /// identity rather than name.
    pub(crate) fn holds(self, item: &Item, login: Option<&str>, opened: Option<bool>) -> bool {
        match self {
            Self::Everyone => true,
            Self::Assigned => login.is_some_and(|login| item.assigned_to(login)),
            Self::Opened => opened.unwrap_or_else(|| {
                login.is_some_and(|login| {
                    item.author
                        .as_deref()
                        .is_some_and(|author| author.eq_ignore_ascii_case(login))
                })
            }),
            Self::Unassigned => item.assignee.is_none(),
        }
    }
}

impl OrchestratorView {
    /// Whether the scope tabs show: on Issues, once an account reads one of
    /// the repositories.
    pub(super) fn scope_shown(&self) -> bool {
        self.tab == Tab::Issues && self.repos.iter().any(|repo| repo.reading_login().is_some())
    }

    /// The scope the Issues list is narrowed to.
    pub(super) fn scope(&self) -> Scope {
        self.scope_given(&self.scope_counts)
    }

    /// The scope picked, else what is assigned to the account while
    /// `counts` holds some of it; everyone's while the tabs are hidden.
    fn scope_given(&self, counts: &ScopeCounts) -> Scope {
        if !self.scope_shown() {
            return Scope::Everyone;
        }
        self.scope
            .unwrap_or(if counts[Scope::Assigned.index()] > 0 {
                Scope::Assigned
            } else {
                Scope::Everyone
            })
    }

    /// `rows` narrowed to the scope, and what each scope would hold. A row
    /// kept without its parent stands on its own; the open item's row stays.
    pub(super) fn scoped(
        &self,
        rows: Vec<ItemRow>,
        revealed: Option<&str>,
    ) -> (Vec<ItemRow>, ScopeCounts) {
        let holds = |scope: Scope, row: &ItemRow| {
            let repo = &self.repos[row.repo];
            let item = self.row_item(row);
            scope.holds(item, repo.reading_login(), repo.opened_by_identity(item))
        };
        let counts = Scope::ALL.map(|scope| rows.iter().filter(|row| holds(scope, row)).count());
        let scope = self.scope_given(&counts);
        if scope == Scope::Everyone {
            return (rows, counts);
        }
        let kept = rows
            .into_iter()
            .filter(|row| {
                holds(scope, row) || revealed == Some(self.row_item(row).key.canonical().as_str())
            })
            .map(|row| ItemRow {
                depth: 0,
                children: None,
                ..row
            })
            .collect();
        (kept, counts)
    }

    /// The scope tabs, each with how many issues it holds.
    pub(super) fn render_scope(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.scope_shown() {
            return None;
        }
        let look = &self.look;
        let theme = &look.theme;
        let picked = self.scope();
        let tabs = Scope::ALL.into_iter().map(|scope| {
            let on = scope == picked;
            let last = scope.index() + 1 == Scope::ALL.len();
            let hover = theme.surface;
            let count = self.scope_counts[scope.index()];
            div()
                .id(("orchestrator-scope", scope.index()))
                .debug_selector(move || format!("orchestrator-scope-{}", scope.index()))
                .flex()
                .items_center()
                .gap_1()
                .px_3()
                .py(px(4.))
                .cursor_pointer()
                .text_size(look.small())
                .when(!last, |el| el.border_r_1().border_color(rgb(theme.active)))
                .when(on, |el| {
                    el.bg(rgb(theme.primary_wash()))
                        .text_color(rgb(theme.primary()))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(!on, |el| {
                    el.text_color(rgb(theme.subtext()))
                        .hover(move |style| style.bg(rgb(hover)))
                })
                .child(scope.label())
                .child(
                    look.muted(count.to_string())
                        .font_weight(FontWeight::NORMAL),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.scope = Some(scope);
                    this.refresh_rows();
                    cx.notify();
                }))
        });
        Some(
            div()
                .debug_selector(|| "orchestrator-scopes".into())
                .flex_none()
                .flex()
                .px_4()
                .pb_2()
                .child(
                    div()
                        .flex()
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .overflow_hidden()
                        .children(tabs),
                ),
        )
    }
}
