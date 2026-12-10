//! What each chapter and spot says, in the current language.
// i18n: migrated
use super::{Chapter, Spot};
use crate::i18n::fl;

/// A chapter's words, or a spot's, which have no icon or hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) body: String,
    /// Where to try it, under the body.
    pub(crate) hint: String,
}

impl Text {
    pub(crate) fn chapter(chapter: Chapter) -> Self {
        let (name, title, body, hint) = match chapter {
            Chapter::Welcome => (
                fl!("tour-welcome-name"),
                fl!("tour-welcome-title"),
                fl!("tour-welcome-body"),
                fl!("tour-welcome-hint"),
            ),
            Chapter::Workspaces => (
                fl!("tour-workspaces-name"),
                fl!("tour-workspaces-title"),
                fl!("tour-workspaces-body"),
                fl!("tour-workspaces-hint"),
            ),
            Chapter::Chats => (
                fl!("tour-chats-name"),
                fl!("tour-chats-title"),
                fl!("tour-chats-body"),
                fl!("tour-chats-hint"),
            ),
            Chapter::Worktrees => (
                fl!("tour-worktrees-name"),
                fl!("tour-worktrees-title"),
                fl!("tour-worktrees-body"),
                fl!("tour-worktrees-hint"),
            ),
            Chapter::PullRequests => (
                fl!("tour-pull-requests-name"),
                fl!("tour-pull-requests-title"),
                fl!("tour-pull-requests-body"),
                fl!("tour-pull-requests-hint"),
            ),
            Chapter::Machines => (
                fl!("tour-machines-name"),
                fl!("tour-machines-title"),
                fl!("tour-machines-body"),
                fl!("tour-machines-hint"),
            ),
            Chapter::Phone => (
                fl!("tour-phone-name"),
                fl!("tour-phone-title"),
                fl!("tour-phone-body"),
                fl!("tour-phone-hint"),
            ),
            Chapter::MakeItYours => (
                fl!("tour-make-it-yours-name"),
                fl!("tour-make-it-yours-title"),
                fl!("tour-make-it-yours-body"),
                fl!("tour-make-it-yours-hint"),
            ),
        };
        Self {
            name,
            title,
            body,
            hint,
        }
    }

    pub(crate) fn spot(spot: Spot) -> Self {
        let (title, body) = match spot {
            Spot::ActivityBar => (
                fl!("tour-spot-activity-bar-title"),
                fl!("tour-spot-activity-bar-body"),
            ),
            Spot::Sidebar => (
                fl!("tour-spot-sidebar-title"),
                fl!("tour-spot-sidebar-body"),
            ),
            Spot::Tabs => (fl!("tour-spot-tabs-title"), fl!("tour-spot-tabs-body")),
            Spot::StatusBar => (
                fl!("tour-spot-status-bar-title"),
                fl!("tour-spot-status-bar-body"),
            ),
        };
        Self {
            name: String::new(),
            title,
            body,
            hint: String::new(),
        }
    }
}

/// The chapter's icon in the deck.
pub(crate) fn icon(chapter: Chapter) -> &'static str {
    match chapter {
        Chapter::Welcome => "icons/play.svg",
        Chapter::Workspaces => "icons/terminal.svg",
        Chapter::Chats => "icons/chat.svg",
        Chapter::Worktrees => "icons/fan-out.svg",
        Chapter::PullRequests => "icons/pull-request.svg",
        Chapter::Machines => "icons/devices.svg",
        Chapter::Phone => "icons/phone.svg",
        Chapter::MakeItYours => "icons/theme.svg",
    }
}
