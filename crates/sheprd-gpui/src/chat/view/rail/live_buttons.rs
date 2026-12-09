//! The live side of agent rail buttons: whether a button's conditions
//! ([`RailWhen`]) hold now, from the app's own pull request lookups and
//! Greptile review, and what a merge button says while it waits for its
//! confirmation or runs.

use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        rail_merge::{self, Armed, MergeButton},
    },
    i18n::fl,
    pull_request::{MergeState, Outcome, PullRequest},
};
use sheprd_chat_protocol::{RailAction, RailButton, RailWhen};
use std::time::Instant;

/// Whether `when`, a condition on pull request `pr`, holds. Greptile
/// conditions are answered by [`SheprdWindow::rail_when_holds`].
pub(super) fn pr_condition(when: &RailWhen, pr: &PullRequest) -> bool {
    match when {
        RailWhen::PrReady { .. } => rail_merge::ready(pr),
        RailWhen::PrConflicts { .. } => pr.merge_state_status == MergeState::Dirty,
        RailWhen::ChecksFailed { .. } => pr.checks_outcome() == Some(Outcome::Failed),
        RailWhen::GreptileBelow { .. } => false,
    }
}

impl SheprdWindow {
    /// Whether `when` holds now. Unknown is no: a pull request the app has
    /// not looked up, or a review Greptile has not scored, shows nothing.
    pub(super) fn rail_when_holds(&self, chat: &ChatPane, when: &RailWhen) -> bool {
        if let RailWhen::GreptileBelow { score, .. } = when {
            return self
                .chat_greptile_score(chat)
                .is_some_and(|best| best < *score);
        }
        self.menu
            .pr_cache
            .by_url(when.url())
            .is_some_and(|pr| pr_condition(when, &pr))
    }

    /// Greptile's confidence in the chat's pull requests, out of 5.
    #[cfg(feature = "greptile")]
    fn chat_greptile_score(&self, chat: &ChatPane) -> Option<u8> {
        self.chat_greptile_insights(chat)?.best_confidence()
    }

    #[cfg(not(feature = "greptile"))]
    fn chat_greptile_score(&self, _: &ChatPane) -> Option<u8> {
        None
    }

    /// Whether `button` shows: always without conditions, else while any of
    /// them holds.
    pub(super) fn rail_button_shown(&self, chat: &ChatPane, button: &RailButton) -> bool {
        button.when.is_empty()
            || button
                .when
                .iter()
                .any(|when| self.rail_when_holds(chat, when))
    }

    /// How merge button `id` of chat `pane`, which merges `url`, shows now,
    /// and its label.
    pub(super) fn rail_merge_button(
        &self,
        pane: &str,
        id: &str,
        url: &str,
        label: &str,
    ) -> (MergeButton, String) {
        let pr = self.menu.pr_cache.by_url(url);
        let armed = Armed {
            pane,
            button: id,
            url,
        };
        let shown = self.rail_merge.button(armed, pr.as_deref(), Instant::now());
        let label = match shown {
            MergeButton::Confirm => fl!(
                "chat-rail-merge-confirm",
                number = pr.as_ref().map_or(0, |pr| pr.number)
            ),
            MergeButton::Merging => fl!("chat-rail-merge-running"),
            MergeButton::Ready | MergeButton::Blocked => label.to_owned(),
        };
        (shown, label)
    }
}

/// The pull request a merge button merges.
pub(super) fn merge_url(button: &RailButton) -> Option<&str> {
    match &button.action {
        RailAction::MergePullRequest { url } => Some(url),
        _ => None,
    }
}
