//! Text shortcuts (`crate::text_shortcuts`) in the orchestrator dispatch and
//! PR review dialog: quick-pick chips, a searchable shortcuts picker with a
//! link to Settings, and `/` slash completion directly in Extra Instructions.
//! Picking a shortcut appends its text to Extra Instructions (or replaces the
//! `/query` prefix) and records its use without submitting the dialog, so the
//! user can review or combine instructions before dispatching.

use super::{Dialog, OrchestratorView};
use crate::{
    config::corners,
    i18n::fl,
    notifications::safe_text,
    search_input::{self, SearchInput},
    text_shortcuts::{self, Store},
};
use gpui::{prelude::*, *};
use sheprd_remote_control::control::shortcuts::TextShortcut;

/// Quick-pick chips shown directly under Extra Instructions.
const QUICK_CHIPS: usize = 5;
/// Matching shortcuts shown when typing `/query` in Extra Instructions.
const SLASH_MATCHES: usize = 8;

/// Dialog-local state for the text shortcuts picker and `/` completion list.
pub(super) struct ShortcutsState {
    pub(super) open: bool,
    pub(super) search: Entity<SearchInput>,
    pub(super) scroll: ScrollHandle,
    pub(super) selected: usize,
    pub(super) slash_selected: usize,
    pub(super) slash_dismissed: bool,
    _subscriptions: Vec<Subscription>,
}

impl ShortcutsState {
    #[cfg(test)]
    pub(super) fn detached(cx: &mut App) -> Self {
        Self {
            open: false,
            search: cx.new(SearchInput::new),
            scroll: ScrollHandle::new(),
            selected: 0,
            slash_selected: 0,
            slash_dismissed: false,
            _subscriptions: Vec::new(),
        }
    }

    pub(super) fn new(
        extra: &Entity<SearchInput>,
        look: &crate::orchestrator::view::Look,
        cx: &mut Context<OrchestratorView>,
    ) -> Self {
        let (ui, theme) = (look.ui.clone(), look.theme.clone());
        let search = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("chat-shortcuts-search"), cx);
            input.set_appearance(ui, theme, cx);
            input
        });
        let watch_extra = cx.subscribe(extra, |this, _, _: &search_input::Changed, cx| {
            if let Some(dialog) = &mut this.dialog {
                dialog.shortcuts.slash_selected = 0;
                dialog.shortcuts.slash_dismissed = false;
                cx.notify();
            }
        });
        let watch_search = cx.subscribe(&search, |this, _, _: &search_input::Changed, cx| {
            if let Some(dialog) = &mut this.dialog {
                dialog.shortcuts.selected = 0;
                dialog.shortcuts.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        Self {
            open: false,
            search,
            scroll: ScrollHandle::new(),
            selected: 0,
            slash_selected: 0,
            slash_dismissed: false,
            _subscriptions: vec![watch_extra, watch_search],
        }
    }
}

/// The `/query` typed at the start of `text`, when no whitespace follows it.
pub(super) fn slash_query(text: &str) -> Option<&str> {
    text.strip_prefix('/')
        .filter(|typed| !typed.contains(char::is_whitespace))
}

/// Matching shortcuts for a `/query` prefix, capped to [`SLASH_MATCHES`].
fn slash_matches<'a>(shortcuts: &'a [TextShortcut], text: &str) -> Vec<&'a TextShortcut> {
    let Some(typed) = slash_query(text) else {
        return Vec::new();
    };
    shortcuts
        .iter()
        .filter(|shortcut| text_shortcuts::matches(shortcut, typed))
        .take(SLASH_MATCHES)
        .collect()
}

/// A shortcut's text collapsed to a single line for compact previews.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a shortcut was picked from, which decides whether it replaces a
/// `/query` prefix or appends to the existing draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PickedFrom {
    Slash,
    Picker,
}

impl OrchestratorView {
    /// Applies shortcut (`id`, `text`) to the dispatch dialog's Extra
    /// Instructions field, records its use, closes the picker, and focuses
    /// the field at the end of its text.
    pub(super) fn apply_dialog_shortcut(
        &mut self,
        id: &str,
        text: &str,
        from: PickedFrom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let extra = dialog.extra.clone();
        let next = match from {
            PickedFrom::Slash => text.to_owned(),
            PickedFrom::Picker => {
                let current = extra.read(cx).text().to_owned();
                text_shortcuts::drafted(&current, text)
            }
        };
        dialog.shortcuts.open = false;
        dialog.shortcuts.selected = 0;
        dialog.shortcuts.slash_selected = 0;
        dialog.shortcuts.slash_dismissed = false;
        if dialog.problem == Some(super::Problem::Extra) {
            dialog.problem = None;
        }
        dialog
            .shortcuts
            .search
            .update(cx, |input, cx| input.clear(cx));
        extra.update(cx, |input, cx| input.set_text_at(&next, next.len(), cx));
        Store::record_use(cx, id);
        let focus = extra.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Toggles the shortcuts picker inside the dispatch dialog.
    pub(super) fn toggle_dialog_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        dialog.shortcuts.open = !dialog.shortcuts.open;
        dialog.shortcuts.selected = 0;
        dialog.shortcuts.scroll.scroll_to_item(0);
        dialog
            .shortcuts
            .search
            .update(cx, |input, cx| input.clear(cx));
        let focus = if dialog.shortcuts.open {
            dialog.shortcuts.search.read(cx).focus.clone()
        } else {
            dialog.extra.read(cx).focus.clone()
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Handles keys for the shortcuts picker or `/` completion list before
    /// the dialog's own Enter/Escape handler runs.
    pub(super) fn shortcuts_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = &self.dialog else {
            return false;
        };
        let list = Store::current(cx);
        if dialog.shortcuts.open {
            let query = dialog.shortcuts.search.read(cx).text().to_owned();
            let found: Vec<(String, String)> = list
                .shortcuts
                .iter()
                .filter(|shortcut| text_shortcuts::matches(shortcut, &query))
                .map(|shortcut| (shortcut.id.clone(), shortcut.text.clone()))
                .collect();
            return match key {
                "escape" => {
                    self.toggle_dialog_shortcuts(window, cx);
                    true
                }
                "down" if !found.is_empty() => {
                    if let Some(dialog) = &mut self.dialog {
                        let next = (dialog.shortcuts.selected + 1) % found.len();
                        dialog.shortcuts.selected = next;
                        dialog.shortcuts.scroll.scroll_to_item(next);
                    }
                    cx.notify();
                    true
                }
                "up" if !found.is_empty() => {
                    if let Some(dialog) = &mut self.dialog {
                        let len = found.len();
                        let next = (dialog.shortcuts.selected + len - 1) % len;
                        dialog.shortcuts.selected = next;
                        dialog.shortcuts.scroll.scroll_to_item(next);
                    }
                    cx.notify();
                    true
                }
                "enter" => {
                    let index = dialog.shortcuts.selected.min(found.len().saturating_sub(1));
                    if let Some((id, text)) = found.get(index) {
                        self.apply_dialog_shortcut(id, text, PickedFrom::Picker, window, cx);
                    }
                    true
                }
                _ => false,
            };
        }
        if dialog.shortcuts.slash_dismissed || !dialog.extra.read(cx).focus.is_focused(window) {
            return false;
        }
        let extra_text = dialog.extra.read(cx).text().to_owned();
        let matches: Vec<(String, String)> = slash_matches(&list.shortcuts, &extra_text)
            .into_iter()
            .map(|shortcut| (shortcut.id.clone(), shortcut.text.clone()))
            .collect();
        if matches.is_empty() {
            return false;
        }
        match key {
            "escape" => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.shortcuts.slash_dismissed = true;
                }
                cx.notify();
                true
            }
            "down" => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.shortcuts.slash_selected =
                        (dialog.shortcuts.slash_selected + 1) % matches.len();
                }
                cx.notify();
                true
            }
            "up" => {
                if let Some(dialog) = &mut self.dialog {
                    let len = matches.len();
                    dialog.shortcuts.slash_selected =
                        (dialog.shortcuts.slash_selected + len - 1) % len;
                }
                cx.notify();
                true
            }
            "enter" | "tab" => {
                let index = dialog
                    .shortcuts
                    .slash_selected
                    .min(matches.len().saturating_sub(1));
                if let Some((id, text)) = matches.get(index) {
                    self.apply_dialog_shortcut(id, text, PickedFrom::Slash, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    /// Renders the Extra Instructions section: label + Shortcuts toggle, the
    /// text field, quick-pick chips or `/` completion matches, and the
    /// searchable shortcuts picker when open.
    pub(super) fn render_extra_section(
        &self,
        dialog: &Dialog,
        field: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = &self.look;
        let theme = &look.theme;
        let list = Store::current(cx);
        let open = dialog.shortcuts.open;
        let toggle = div()
            .id("orchestrator-shortcuts-toggle")
            .debug_selector(|| "orchestrator-shortcuts-toggle".into())
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py(px(2.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .when(open, |el| el.bg(rgb(theme.active)))
            .hover(|el| el.bg(rgb(theme.active)))
            .text_size(look.small())
            .text_color(rgb(if open {
                theme.foreground
            } else {
                theme.subtext()
            }))
            .child(look.icon(
                "icons/note.svg",
                11.,
                if open {
                    theme.foreground
                } else {
                    theme.subtext()
                },
            ))
            .child(fl!("chat-shortcuts-heading"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_dialog_shortcuts(window, cx);
            }));

        let extra_text = dialog.extra.read(cx).text().to_owned();
        let slash = if !open && !dialog.shortcuts.slash_dismissed {
            slash_matches(&list.shortcuts, &extra_text)
        } else {
            Vec::new()
        };

        let quick_chips = (!open && slash.is_empty() && !list.shortcuts.is_empty()).then(|| {
            div()
                .debug_selector(|| "orchestrator-shortcuts-chips".into())
                .flex()
                .flex_wrap()
                .gap_1()
                .children(list.shortcuts.iter().take(QUICK_CHIPS).enumerate().map(
                    |(index, shortcut)| {
                        let id = shortcut.id.clone();
                        let text = shortcut.text.clone();
                        div()
                            .id(("orchestrator-shortcut-chip", index))
                            .debug_selector(move || format!("orchestrator-shortcut-chip-{index}"))
                            .px_2()
                            .py(px(2.))
                            .rounded(px(corners::SMALL))
                            .bg(rgb(theme.surface))
                            .border_1()
                            .border_color(rgb(theme.active))
                            .cursor_pointer()
                            .hover(|el| el.bg(rgb(theme.active)))
                            .text_size(look.small())
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(&shortcut.label(), 32))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_dialog_shortcut(
                                    &id,
                                    &text,
                                    PickedFrom::Picker,
                                    window,
                                    cx,
                                );
                            }))
                    },
                ))
        });

        let slash_list = (!slash.is_empty()).then(|| {
            let selected = dialog
                .shortcuts
                .slash_selected
                .min(slash.len().saturating_sub(1));
            div()
                .debug_selector(|| "orchestrator-shortcuts-slash".into())
                .flex()
                .flex_col()
                .p(px(4.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.surface))
                .children(slash.into_iter().enumerate().map(|(index, shortcut)| {
                    self.render_shortcut_row(
                        "orchestrator-slash-shortcut",
                        index,
                        shortcut,
                        index == selected,
                        PickedFrom::Slash,
                        cx,
                    )
                }))
        });

        let picker = open.then(|| self.render_shortcuts_picker(dialog, &list.shortcuts, cx));

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(look.label(fl!("orchestrator-section-extra")))
                    .child(toggle),
            )
            .child(field)
            .children(quick_chips)
            .children(slash_list)
            .children(picker)
            .into_any_element()
    }

    fn render_shortcuts_picker(
        &self,
        dialog: &Dialog,
        shortcuts: &[TextShortcut],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = &self.look;
        let theme = &look.theme;
        let query = dialog.shortcuts.search.read(cx).text().to_owned();
        let found: Vec<&TextShortcut> = shortcuts
            .iter()
            .filter(|shortcut| text_shortcuts::matches(shortcut, &query))
            .collect();
        let selected = dialog.shortcuts.selected.min(found.len().saturating_sub(1));

        let mut rows: Vec<AnyElement> = found
            .into_iter()
            .enumerate()
            .map(|(index, shortcut)| {
                self.render_shortcut_row(
                    "orchestrator-picker-shortcut",
                    index,
                    shortcut,
                    index == selected,
                    PickedFrom::Picker,
                    cx,
                )
                .into_any_element()
            })
            .collect();

        if rows.is_empty() {
            let note = if shortcuts.is_empty() {
                fl!("chat-shortcuts-empty")
            } else {
                fl!("chat-shortcuts-no-match")
            };
            rows.push(
                div()
                    .debug_selector(|| "orchestrator-shortcuts-none".into())
                    .px_2()
                    .py_1()
                    .text_size(look.small())
                    .text_color(rgb(theme.muted))
                    .child(note)
                    .into_any_element(),
            );
        }

        let edit = div()
            .id("orchestrator-shortcuts-edit")
            .debug_selector(|| "orchestrator-shortcuts-edit".into())
            .flex()
            .items_center()
            .gap(px(6.))
            .mt_1()
            .px_2()
            .py(px(5.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .text_size(look.small())
            .text_color(rgb(theme.subtext()))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme.active)))
            .child(look.icon("icons/pencil.svg", 11., theme.subtext()))
            .child(fl!("chat-shortcuts-edit"))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(dialog) = &mut this.dialog {
                    dialog.shortcuts.open = false;
                }
                cx.emit(super::super::Event::OpenTextShortcuts);
                cx.notify();
            }));

        div()
            .id("orchestrator-shortcuts-picker")
            .debug_selector(|| "orchestrator-shortcuts-picker".into())
            .flex()
            .flex_col()
            .gap_1()
            .p(px(4.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(
                div()
                    .debug_selector(|| "orchestrator-shortcuts-search".into())
                    .px_2()
                    .py(px(3.))
                    .rounded(px(corners::SMALL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .bg(rgb(theme.background))
                    .child(dialog.shortcuts.search.clone()),
            )
            .child(
                div()
                    .id("orchestrator-shortcuts-rows")
                    .debug_selector(|| "orchestrator-shortcuts-rows".into())
                    .flex()
                    .flex_col()
                    .max_h(px(200.))
                    .overflow_y_scroll()
                    .track_scroll(&dialog.shortcuts.scroll)
                    .children(rows),
            )
            .child(edit)
    }

    fn render_shortcut_row(
        &self,
        prefix: &'static str,
        index: usize,
        shortcut: &TextShortcut,
        highlighted: bool,
        from: PickedFrom,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let look = &self.look;
        let theme = &look.theme;
        let id = shortcut.id.clone();
        let text = shortcut.text.clone();
        div()
            .id((prefix, index))
            .debug_selector(move || format!("{prefix}-{index}"))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(1.))
            .px_2()
            .py(px(4.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .when(highlighted, |row| row.bg(rgb(theme.active)))
            .hover(|row| row.bg(rgb(theme.active)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(look.small())
                            .font_weight(FontWeight::MEDIUM)
                            .child(safe_text(&shortcut.label(), 80)),
                    )
                    .when(shortcut.pinned, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(5.))
                                .py(px(1.))
                                .rounded(px(corners::SMALL))
                                .bg(rgb(theme.background))
                                .text_size(px(10.))
                                .text_color(rgb(theme.subtext()))
                                .child(fl!("chat-shortcuts-pinned")),
                        )
                    }),
            )
            .child(
                div()
                    .truncate()
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(&one_line(&shortcut.text), 200)),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.apply_dialog_shortcut(&id, &text, from, window, cx);
            }))
    }
}
