//! Shared headings for the sidebar's workspace and agent sections.

use crate::{
    config::{FontConfig, Theme},
    direction::Logical,
    i18n::fl,
    sidebar::{label_text, layout::SidebarLook, line_height},
    window::SheprdWindow,
};
use gpui::{prelude::*, *};

/// A section's heading: `key` names its debug selectors, `label` is its
/// text, cased as the look's headers are.
pub(in crate::sidebar) fn header(
    key: &'static str,
    label: &str,
    font: &FontConfig,
    theme: &Theme,
    look: SidebarLook,
) -> Div {
    div()
        .debug_selector(|| format!("header-{key}"))
        .flex_none()
        .h(px(line_height(font) + 2. * look.density.header_padding()))
        .px(px(look.content_x()))
        .row()
        .items_center()
        .text_size(px(font.size))
        .text_color(rgb(theme.muted))
        .child(
            div()
                .debug_selector(|| format!("header-label-{key}"))
                .child(label_text(&look.header_label(label))),
        )
}

pub(super) struct SpacesFrame {
    pub(super) devices: bool,
    pub(super) headed: bool,
    pub(super) searchable: bool,
    pub(super) tree_search: bool,
    pub(super) look: SidebarLook,
}

impl SheprdWindow {
    /// Wraps the Spaces/Devices scroll list with its heading, search field,
    /// tag switch, drop-zone overlay, and pinned host header.
    pub(super) fn spaces_section(
        &self,
        frame: SpacesFrame,
        spaces: Stateful<Div>,
        search: Option<Stateful<Div>>,
        pinned_host: Option<Stateful<Div>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let font = &self.config.sidebar;
        let theme = &self.theme;
        div()
            .debug_selector(|| "spaces-section".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            // With search on, the heading is its field. Beside it,
            // the button that collapses every host.
            .child(
                div()
                    .row()
                    .items_center()
                    .child(
                        frame
                            .searchable
                            .then_some(crate::sidebar::search::Heading::Spaces)
                            .or(frame
                                .tree_search
                                .then_some(crate::sidebar::search::Heading::DeviceTree))
                            .and_then(|heading| {
                                self.search_heading(heading, frame.look, window, cx)
                            })
                            .unwrap_or_else(|| {
                                let (key, label) = if frame.devices {
                                    ("devices", fl!("sidebar-header-devices"))
                                } else {
                                    ("spaces", fl!("sidebar-header-spaces"))
                                };
                                header(key, &label, font, theme, frame.look)
                            })
                            .flex_1()
                            .min_w_0(),
                    )
                    .children(self.sidebar_heading_buttons(frame.look, cx))
                    .children(self.merge_hosts_button(frame.look, cx)),
            )
            .children(frame.headed.then(|| self.tag_switch(cx)).flatten())
            // The wrapper clips the pinned header as the next host's
            // pushes it up, so it never paints over the title above.
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .map(|list| {
                        if self.showing_host_drop_zones(cx) {
                            list.child(self.render_host_drop_zones(frame.look, cx))
                        } else {
                            match search {
                                Some(results) => list.child(results),
                                None => list
                                    .child(spaces)
                                    .children(pinned_host.map(crate::mark_layer::covering)),
                            }
                        }
                    }),
            )
    }
}
