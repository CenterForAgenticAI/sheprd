//! Lines under a workspace row: where it came from, and the ports it
//! listens on.

use crate::{SheprdWindow, direction::Logical, sidebar::line_height};
use gpui::{prelude::*, *};
use sheprd_session::Workspace;

impl SheprdWindow {
    /// Where `workspace` was made from, as a line under its row keyed by
    /// `key`, starting under its label (`left`) and ending at `right`; a
    /// click opens it.
    pub(super) fn origin_line(
        &self,
        index: usize,
        workspace: &Workspace,
        key: &str,
        padding: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let origin = self.workspace_origin(index, workspace, cx)?;
        let line = crate::sidebar::origin_line::element(
            key,
            &origin,
            padding,
            &self.config.sidebar,
            &self.theme,
        );
        Some(
            self.chrome_stop(crate::window::chrome_focus::Region::Sidebar, line)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_space_origin(&origin, window, cx);
                })),
        )
    }

    /// The ports workspace `ids` of the endpoint at `index` listens on, as
    /// chips starting under the row's label (`left`) and ending at `right`;
    /// None while it listens on none or ports are hidden.
    pub(super) fn ports_line(
        &self,
        index: usize,
        (endpoint_id, workspace_id): (&str, &str),
        (left, right): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.config.show_listening_ports {
            return None;
        }
        let listed = self.listed_ports(index, workspace_id)?;
        let font = &self.config.sidebar;
        let size = (font.size * 0.85).round();
        Some(
            div()
                .debug_selector(|| format!("ports-{endpoint_id}-{workspace_id}"))
                .h(px(line_height(font)))
                .flex_none()
                .w_full()
                .min_w_0()
                .ps(px(left))
                .pe(px(right))
                .text_size(px(size))
                .child(crate::listening_ports::chips(
                    listed,
                    (endpoint_id, workspace_id),
                    &self.tunnels,
                    &self.theme,
                    size,
                    cx,
                )),
        )
    }
}
