//! A count at the end of a shared agent's row: how many guests are reading
//! its shared session now, from this computer's daemon
//! (`remote::Supervisor::pane_viewers`). Shares hosted elsewhere show none.

use super::listed::Listed;
use crate::SheprdWindow;
use crate::chat::drafts::Place;
use crate::direction::Logical;
use crate::i18n::fl;
use gpui::{prelude::*, *};

/// The room the count takes at the row's end, beside any other marks.
pub(in crate::sidebar) const WATCHING_SLOT: f32 = 30.;

impl SheprdWindow {
    /// How many guests read `agent`'s shared chat now; `None` when it is not
    /// shared from here or no chat view is open for it.
    pub(crate) fn listed_viewers(
        &self,
        index: usize,
        agent: &Listed<'_>,
        cx: &App,
    ) -> Option<usize> {
        let pane = match self.listed_draft_place(index, agent)? {
            Place::Herdr { pane, .. } => pane,
            Place::Core { key } => key,
            Place::LocalMoltis { .. } => return None,
        };
        let chat = self.chats.pane(&pane)?;
        let key = crate::remote::share_pane_key(&chat.target);
        crate::remote::Supervisor::pane_viewers(&key, cx).filter(|count| *count > 0)
    }

    /// The count at a shared agent's row end, inset by `after`, the room the
    /// row's other end marks take.
    pub(in crate::sidebar) fn watching_mark(
        &self,
        index: usize,
        agent: &Listed<'_>,
        after: f32,
        cx: &App,
    ) -> Option<Stateful<Div>> {
        let count = self.listed_viewers(index, agent, cx)?;
        let selector = format!(
            "agent-watching-{}-{}",
            self.endpoints.get(index)?.id,
            agent.id()
        );
        let accent = crate::menu::accent(&self.theme);
        Some(
            div()
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .role(Role::Image)
                .aria_label(fl!("sidebar-agent-watching", count = count))
                .absolute()
                .bottom(px(2.))
                .inset_e(px(2. + after))
                .h(px(14.))
                .flex()
                .items_center()
                .gap(px(2.))
                .text_size(px(10.))
                .text_color(accent)
                .child(svg().path("icons/user.svg").size(px(9.)).text_color(accent))
                .child(count.min(99).to_string()),
        )
    }
}
