//! The top bar's pull request link, shared by this computer's checkouts
//! (beside the Git button) and a remote device's (read-only, as its sidebar
//! row and the chat's right pane show it, since Git actions run here only).

use super::in_bar;
use crate::{
    SheprdWindow, config::Theme, direction::Logical, fonts::StyledFont, pull_request::PullRequest,
};
use gpui::{prelude::*, *};

/// What the link shows of a pull request.
pub(super) struct Link {
    number: String,
    color: u32,
    additions: u64,
    deletions: u64,
    url: String,
    /// Whether its base and size are known: a device's report may not say.
    details: bool,
    /// The chat's right pane already shows it, so the link leaves out its
    /// counts, and a one-row header leaves the link out.
    pub(super) in_rail: bool,
}

impl Link {
    pub(super) fn of(pr: &PullRequest, theme: &Theme, in_rail: bool) -> Self {
        Self {
            number: format!("#{}", pr.number),
            color: crate::pull_request::color(pr, theme),
            additions: pr.additions,
            deletions: pr.deletions,
            url: pr.url.clone(),
            details: pr.has_details(),
            in_rail,
        }
    }
}

/// The number, colored by where it stands, and its counts; a click opens it.
pub(super) fn pull_request_link(theme: &Theme, background: Rgba, link: Link) -> Stateful<Div> {
    let Link {
        number,
        color,
        additions,
        deletions,
        url,
        details,
        in_rail,
    } = link;
    div()
        .id("titlebar-git-pr-link")
        .map(in_bar)
        .debug_selector(|| "titlebar-git-pr-link".into())
        .row()
        .items_center()
        .gap(px(4.))
        .h(px(24.))
        .px(px(6.))
        .rounded(px(crate::config::corners::CONTROL))
        .cursor_pointer()
        .hover(|link| link.bg(background.blend(rgba((theme.foreground << 8) | 0x14))))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.open_url(&url);
        })
        .child(
            div()
                .debug_selector(|| "titlebar-git-pr".into())
                .text_color(rgb(color))
                .child(number),
        )
        .when(!in_rail, |link| {
            link.child(
                div()
                    .debug_selector(|| "titlebar-git-pr-lines".into())
                    // A host's report may not say.
                    .when(!details, |lines| lines.hidden())
                    .row()
                    .child(
                        div()
                            .debug_selector(|| "titlebar-git-pr-additions".into())
                            .text_color(rgb(theme.ink(theme.palette[2])))
                            .child(format!("+{}", crate::sidebar::compact(additions))),
                    )
                    .child(div().text_color(rgb(theme.muted)).child("/"))
                    .child(
                        div()
                            .debug_selector(|| "titlebar-git-pr-deletions".into())
                            .text_color(rgb(theme.ink(theme.palette[1])))
                            .child(format!("-{}", crate::sidebar::compact(deletions))),
                    ),
            )
        })
}

impl SheprdWindow {
    /// The checkout in front on a remote device, the chat shown in the
    /// header's first: its pull request, as its sidebar row reads it, and
    /// whether work waits for a commit, as its pencil says. `None` for this
    /// computer's checkouts, which the Git button shows.
    fn remote_checkout(&self, cx: &App) -> Option<(Option<PullRequest>, bool)> {
        let (index, id) = self
            .header_chat(cx)
            .and_then(|(chat, _)| self.chat_workspace_id(chat))
            .or_else(|| {
                let snapshot = self.live.snapshot.as_deref()?;
                Some((
                    self.selected_endpoint,
                    snapshot.focused_workspace_id.clone()?,
                ))
            })?;
        if !self.endpoints.get(index)?.connection.target.is_remote() {
            return None;
        }
        let sessions = self.sessions(index);
        let workspace = sessions.each().find_map(|session| session.workspace(&id))?;
        let pr = self
            .endpoint_pr_view(index)
            .and_then(|view| self.cached_workspace_pr(&view, workspace));
        let uncommitted = self
            .uncommitted_source(index, cx)
            .and_then(|source| source.of(workspace))
            .unwrap_or(false);
        (pr.is_some() || uncommitted).then_some((pr, uncommitted))
    }

    /// A remote checkout's pull request link and pencil, where this
    /// computer's Git button would sit.
    pub(super) fn render_remote_pull_request(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (pr, uncommitted) = self.remote_checkout(cx)?;
        let theme = &self.theme;
        let font = &self.config.ui;
        let background = rgb(theme.surface).blend(rgba(0xffffff1a));
        let one_row = self.config.header_layout == crate::config::HeaderLayout::OneRow
            && self.tab_bar_position() == crate::herdr_settings::TabBarPosition::Top;
        let link = pr
            .map(|pr| Link::of(&pr, theme, self.chat_displays_pull_request(&pr.url, cx)))
            .filter(|link| !(link.in_rail && one_row));
        Some(
            div()
                .debug_selector(|| "titlebar-remote-pr".into())
                .row()
                .items_center()
                .flex_none()
                .h_full()
                .pe(px(2.))
                .gap(px(4.))
                .text_font(font)
                .text_size(px(font.size))
                .children(link.map(|link| pull_request_link(theme, background, link)))
                .when(uncommitted, |slot| {
                    slot.child(
                        crate::icons::uncommitted(theme, 18.)
                            .debug_selector(|| "titlebar-remote-dirty".into()),
                    )
                }),
        )
    }
}
