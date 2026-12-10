//! Drawing the items that may leave a full status bar, and the "+N" button
//! whose shelf holds the ones that did, grouped by what they are about.
// i18n: migrated

use super::overflow::{Item, Lens};
use super::{SheprdWindow, glyph};
use crate::direction::Logical;
use crate::i18n::fl;
use gpui::{prelude::*, *};
use std::time::Duration;

impl SheprdWindow {
    /// One item the bar may give up, or `None` while it has nothing to show.
    /// With a shelf it sits in a box that keeps its whole width, so the bar
    /// measures what it needs rather than what it was squeezed to.
    pub(super) fn status_item(
        &self,
        item: Item,
        shelf: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let items = self.config.status_bar;
        let element = match item {
            Item::DeviceTags => items
                .device_tags
                .then(|| self.render_device_tags_status(cx))
                .flatten()
                .map(IntoElement::into_any_element),
            Item::Mods => self.render_mod_status_items(cx),
            Item::Ports => self
                .render_listening_ports(cx)
                .map(IntoElement::into_any_element),
            Item::SystemLoad => self.render_system_load().map(IntoElement::into_any_element),
            Item::Gpu => self.render_gpu_load().map(IntoElement::into_any_element),
            Item::Disk => self.render_disk_space().map(IntoElement::into_any_element),
            Item::Network => self
                .render_network_quality(cx)
                .map(IntoElement::into_any_element),
            Item::Hosts => self
                .render_hosts_status(cx)
                .map(IntoElement::into_any_element),
            Item::Machines => self.machines_status(cx).map(IntoElement::into_any_element),
            Item::KeepAwake => self
                .caffeine_button(items.keep_awake, cx)
                .map(IntoElement::into_any_element),
            Item::Theme => items.theme.shown().then(|| {
                self.status_button(
                    "status-theme",
                    glyph("icons/theme.svg", self.theme.foreground),
                    fl!("status-bar-theme"),
                    items.theme,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_theme_picker(window, cx);
                }))
                .into_any_element()
            }),
            Item::Shortcuts => items.shortcuts.shown().then(|| {
                self.status_button(
                    "status-keybinds",
                    glyph("icons/keyboard.svg", self.theme.foreground),
                    fl!("status-bar-shortcuts"),
                    items.shortcuts,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_keybinds(window, cx);
                }))
                .into_any_element()
            }),
            Item::ReportIssue => items.report_issue.shown().then(|| {
                self.status_button(
                    "report-issue",
                    self.issue_ring(),
                    fl!("status-bar-report-issue"),
                    items.report_issue,
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_report_issue(cx)))
                .into_any_element()
            }),
        }?;
        if !shelf {
            return Some(element);
        }
        Some(
            div()
                .flex_none()
                .h_full()
                .row()
                .items_center()
                .child(element)
                .into_any_element(),
        )
    }

    /// Whether an item wants a look: a reading past its warning, or phones
    /// waiting for tags. The "+N" button pulses while such an item is on
    /// the shelf, so a full bar hides nothing that needs attention.
    fn status_item_urgent(&self, item: Item, cx: &App) -> bool {
        let sample = || {
            let host = self.selected_host()?;
            self.system_load.get(&host)?.latest().copied()
        };
        match item {
            Item::DeviceTags => {
                self.config.status_bar.device_tags
                    && matches!(
                        crate::device_tags::DeviceTags::status(cx),
                        Some(crate::device_tags::Status::Waiting(_))
                    )
            }
            Item::SystemLoad => sample().is_some_and(|sample| {
                sample
                    .cpu
                    .is_some_and(|cpu| cpu >= crate::system_load::CPU_WARN)
                    || sample
                        .memory
                        .is_some_and(|memory| memory.percent() >= crate::system_load::MEMORY_WARN)
            }),
            Item::Disk => sample().is_some_and(|sample| {
                sample
                    .disk
                    .is_some_and(|disk| disk.used_percent() >= crate::system_load::DISK_WARN)
            }),
            _ => false,
        }
    }

    /// The "+N" button, and its shelf while open: the items that left the
    /// bar, in a column per lens, drawn as they are in the bar.
    pub(super) fn render_overflow_chip(
        &self,
        kinds: &[Item],
        shelved: Vec<(Item, AnyElement)>,
        height: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let count = kinds.len();
        let open = self.status_overflow.is_open();
        let urgent = kinds.iter().any(|item| self.status_item_urgent(*item, cx));
        let label = fl!("status-bar-overflow-label", count = count);
        let chip = div()
            .id("status-overflow")
            .debug_selector(|| "status-overflow".into())
            .map(|control| {
                self.chrome_stop(crate::window::chrome_focus::Region::StatusBar, control)
            })
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(open)
            .flex_none()
            .row()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .rounded(px(crate::config::corners::SMALL))
            .cursor_pointer()
            .when(open, |chip| chip.bg(rgb(theme.active)))
            .hover(|s| s.bg(rgb(theme.active)))
            .when(!open, |chip| chip.tooltip(self.hint(label)))
            .when(urgent, |chip| {
                chip.child(
                    div()
                        .debug_selector(|| "status-overflow-alert".into())
                        .size(px(6.))
                        .flex_none()
                        .rounded_full()
                        .bg(rgb(theme.ink(theme.palette[1])))
                        .with_animation(
                            "status-overflow-pulse",
                            Animation::new(crate::motion::duration(Duration::from_millis(1400)))
                                .repeat(),
                            |dot, delta| {
                                dot.opacity(0.35 + 0.65 * (delta * std::f32::consts::PI).sin())
                            },
                        ),
                )
            })
            .child(fl!("status-bar-overflow", count = count))
            .child(glyph(
                if open {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-up.svg"
                },
                theme.muted,
            ))
            .on_click(cx.listener(|this, _, _, cx| {
                this.status_overflow
                    .set_open(!this.status_overflow.is_open());
                cx.notify();
            }));
        if !open {
            return chip.into_any_element();
        }
        let size = window.viewport_size();
        // A window-wide shield under the shelf: a click anywhere else, the
        // button included, closes it rather than reaching what is below.
        let shield = deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Window)
                .position(point(px(0.), px(0.)))
                .child(
                    div()
                        .id("status-shelf-shield")
                        .w(size.width)
                        .h(size.height)
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.close_status_shelf(cx);
                            }),
                        ),
                ),
        )
        .with_priority(1);
        let shelf = deferred(
            anchored()
                .anchor(Anchor::BottomRight)
                .offset(point(px(0.), px(-4.)))
                .snap_to_window_with_margin(px(8.))
                .child(crate::motion::pop_in(
                    self.render_shelf(shelved, height, size, cx),
                    "status-shelf",
                )),
        )
        .with_priority(2);
        div()
            .relative()
            .flex_none()
            .child(chip)
            .child(shield)
            .child(div().absolute().top_0().right_0().child(shelf))
            .into_any_element()
    }

    /// The shelved items laid out where nothing shows them, so the bar
    /// keeps measuring what each needs while the shelf is closed. Nothing
    /// under an invisible box paints, takes focus, or answers the pointer.
    pub(super) fn render_overflow_probe(&self, shelved: Vec<(Item, AnyElement)>) -> AnyElement {
        let items = shelved.iter().map(|(item, _)| *item).collect();
        div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .row()
            .items_center()
            .on_children_prepainted(self.status_overflow.prober(items))
            .children(
                shelved
                    .into_iter()
                    .map(|(_, element)| div().invisible().child(element)),
            )
            .into_any_element()
    }

    /// Closes the shelf, if open, and any popover an item on it opened,
    /// which would otherwise hang off a row nothing shows; true when it was.
    pub(crate) fn close_status_shelf(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.status_overflow.is_open() {
            return false;
        }
        self.status_overflow.set_open(false);
        self.hosts_popover = false;
        self.suggestions.popover = false;
        cx.notify();
        true
    }

    /// The shelf's columns: a lens's title over its items. It stays inside
    /// the window: the columns wrap, and an item wider than the window, such
    /// as a long list of ports, scrolls sideways within its row.
    fn render_shelf(
        &self,
        shelved: Vec<(Item, AnyElement)>,
        height: Pixels,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let mut columns: [Vec<AnyElement>; 4] = Default::default();
        for (item, element) in shelved {
            let lens = item.lens();
            let column = Lens::ALL.iter().position(|each| *each == lens).unwrap_or(0);
            columns[column].push(element);
        }
        let mut row = 0usize;
        div()
            .id("status-shelf")
            .debug_selector(|| "status-shelf".into())
            .occlude()
            // A click on the shelf acts and then closes it, so a menu an
            // item opens is not left under the shelf's click shield. The
            // capture phase runs first, and the item still sees the click.
            // An item whose own popover the press opened, such as
            // Devices, keeps the shelf open, as that popover hangs off it.
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| {
                if !this.hosts_popover {
                    this.close_status_shelf(cx);
                }
            }))
            .row()
            .flex_wrap()
            .items_start()
            .gap(px(12.))
            .p(px(8.))
            .max_w(viewport.width - px(16.))
            .max_h(viewport.height / 2.)
            .overflow_y_scroll()
            .rounded(px(crate::config::corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .shadow_lg()
            .text_color(rgb(theme.foreground))
            .children(
                Lens::ALL
                    .into_iter()
                    .zip(columns)
                    .filter_map(|(lens, items)| {
                        (!items.is_empty()).then(|| {
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .max_w_full()
                                .child(
                                    div()
                                        .px(px(6.))
                                        .pb(px(2.))
                                        .text_size(px(self.config.ui.size - 1.))
                                        .text_color(rgb(theme.muted))
                                        .child(lens.title()),
                                )
                                .children(items.into_iter().map(|item| {
                                    row += 1;
                                    div()
                                        .id(("status-shelf-item", row))
                                        .max_w_full()
                                        .h(height)
                                        .overflow_x_scroll()
                                        .row()
                                        .items_center()
                                        .child(item)
                                }))
                        })
                    }),
            )
    }
}

#[cfg(test)]
mod tests;
