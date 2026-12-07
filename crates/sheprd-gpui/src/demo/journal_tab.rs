//! Native Demo Journal tab (`Location::DemoJournal`): shows live recorded
//! demo effects with kind filtering and click-to-jump to the target host and
//! terminal tab.
// i18n: migrated

use crate::{
    SheprdWindow,
    browser::{Location, Slot, Store, Tab},
    i18n::fl,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_demo::{Effect, Entry};

/// Per-window state for the live Demo Journal tab.
#[derive(Default)]
pub(crate) struct JournalTabState {
    pub(crate) filter: Option<Effect>,
    pub(crate) last_revision: u64,
    pub(crate) scroll: ScrollHandle,
}

impl SheprdWindow {
    /// Opens the Demo Journal tab in the focused workspace, or focuses the one
    /// already open there.
    pub(crate) fn open_demo_journal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !super::active() {
            return;
        }
        let Some((scope, workspace)) = self.browser_key() else {
            self.show_flash(Flash::warning(fl!("devices-overview-no-workspace")), cx);
            return;
        };
        let existing = cx.try_global::<Store>().and_then(|store| {
            store
                .in_workspace(&scope, &workspace)
                .find(|tab| matches!(tab.location, Some(Location::DemoJournal)))
                .map(|tab| tab.id)
        });
        let opened = existing.or_else(|| {
            Store::update(cx, |store| {
                store.open(scope, &workspace, Some(Location::DemoJournal), None)
            })
        });
        let Some(id) = opened else {
            self.show_flash(Flash::warning(fl!("devices-overview-too-many-tabs")), cx);
            return;
        };
        self.dismiss_menu(window, cx);
        self.show_browser_tab(id, window, cx);
        cx.notify();
    }

    /// Triggers a repaint when new journal entries arrive while the Demo
    /// Journal tab is visible.
    pub(crate) fn poll_demo_journal(&mut self, cx: &mut Context<Self>) {
        let Some(journal) = super::journal() else {
            return;
        };
        let revision = journal.revision();
        if revision != self.demo_journal.last_revision {
            self.demo_journal.last_revision = revision;
            cx.notify();
        }
    }

    pub(crate) fn render_demo_journal_tab(
        &mut self,
        _slot: Slot,
        _tab: &Tab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let border = rgb(theme.active);
        let text = rgb(theme.foreground);
        let text_muted = rgb(theme.muted);
        let accent = rgb(theme.primary());
        let accent_wash = rgb(theme.primary_wash());
        let surface = rgb(theme.surface);
        let background = rgb(theme.background);
        let active_filter = self.demo_journal.filter;
        let all_entries = super::journal().map(|j| j.deliveries()).unwrap_or_default();
        let total = all_entries.len();
        let filtered: Vec<Entry> = all_entries
            .into_iter()
            .rev()
            .filter(|entry| active_filter.is_none_or(|f| entry.effect == f))
            .take(500)
            .collect();

        let header = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(20.))
            .py(px(16.))
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(text)
                            .child(fl!("demo-journal-title")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(text_muted)
                            .child(fl!("demo-journal-count", count = total)),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(text_muted)
                    .child(fl!("demo-journal-subtitle")),
            );

        let all_chip = filter_chip(
            "journal-filter-all",
            fl!("demo-journal-filter-all"),
            active_filter.is_none(),
            &theme,
            cx.listener(|this, _, _, cx| {
                this.demo_journal.filter = None;
                cx.notify();
            }),
        );
        let mut chips = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .px(px(20.))
            .py(px(10.))
            .border_b_1()
            .border_color(border)
            .child(all_chip);
        for effect in Effect::ALL {
            let selected = active_filter == Some(effect);
            chips = chips.child(filter_chip(
                SharedString::from(format!("journal-filter-{}", effect.name())),
                effect.name().to_owned(),
                selected,
                &theme,
                cx.listener(move |this, _, _, cx| {
                    this.demo_journal.filter = if this.demo_journal.filter == Some(effect) {
                        None
                    } else {
                        Some(effect)
                    };
                    cx.notify();
                }),
            ));
        }

        let body = if filtered.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.))
                .text_size(px(13.))
                .text_color(text_muted)
                .child(fl!("demo-journal-empty"))
                .into_any_element()
        } else {
            let mut list = div()
                .id("demo-journal-list")
                .track_scroll(&self.demo_journal.scroll)
                .flex_1()
                .overflow_y_scroll()
                .px(px(20.))
                .py(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.));
            for (index, entry) in filtered.into_iter().enumerate() {
                let host = entry.host.clone();
                let terminal = entry.terminal.clone();
                let jumpable = terminal.is_some();
                let mut row = div()
                    .id(SharedString::from(format!("demo-journal-row-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(surface)
                    .border_1()
                    .border_color(border);
                if jumpable {
                    row = row
                        .cursor_pointer()
                        .hover(move |s| s.border_color(accent))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.jump_to_demo_journal_target(
                                &host,
                                terminal.as_deref(),
                                window,
                                cx,
                            );
                        }));
                }
                row = row
                    .child(
                        div()
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(accent_wash)
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent)
                            .child(entry.effect.name()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(text_muted)
                            .child(entry.host),
                    );
                if let Some(term) = entry.terminal {
                    row = row.child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .py(px(1.))
                            .rounded(px(3.))
                            .bg(border)
                            .text_size(px(11.))
                            .text_color(text)
                            .child(term),
                    );
                }
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(text)
                        .truncate()
                        .child(entry.detail),
                );
                list = list.child(row);
            }
            list.into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(background)
            .child(header)
            .child(chips)
            .child(body)
            .into_any_element()
    }

    fn jump_to_demo_journal_target(
        &mut self,
        host: &str,
        terminal: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(term_id) = terminal else {
            return;
        };
        let endpoint_index = self
            .endpoints
            .iter()
            .position(|ep| match &ep.connection.target {
                sheprd_client::ConnectTarget::Local => host == "demo-studio",
                sheprd_client::ConnectTarget::Demo { host: h } => h == host,
                _ => false,
            })
            .unwrap_or(0);
        let Some(endpoint) = self.endpoints.get(endpoint_index) else {
            return;
        };
        let scope = crate::browser::scope(endpoint);
        let found = cx.try_global::<Store>().and_then(|store| {
            store.in_scope(&scope).find_map(|tab| match &tab.location {
                Some(Location::CoreTerminal { panes, .. })
                    if panes.terminals().iter().any(|t| t.as_str() == term_id) =>
                {
                    Some((tab.id, tab.workspace_id.clone()))
                }
                _ => None,
            })
        });
        if let Some((tab_id, workspace_id)) = found {
            self.go_to_workspace(endpoint_index, &workspace_id, cx);
            self.show_browser_tab(tab_id, window, cx);
            cx.notify();
        }
    }
}

fn filter_chip(
    id: impl Into<ElementId>,
    label: String,
    selected: bool,
    theme: &crate::config::Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let primary = theme.primary();
    div()
        .id(id)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(4.))
        .cursor_pointer()
        .text_size(px(11.))
        .bg(if selected {
            rgb(primary)
        } else {
            rgb(theme.surface)
        })
        .text_color(if selected {
            rgb(theme.text_on(primary))
        } else {
            rgb(theme.muted)
        })
        .border_1()
        .border_color(if selected {
            rgb(primary)
        } else {
            rgb(theme.active)
        })
        .child(label)
        .on_click(on_click)
}
