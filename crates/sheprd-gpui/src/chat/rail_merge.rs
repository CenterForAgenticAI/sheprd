//! The merges agent rail buttons ask for (`RailAction::MergePullRequest`):
//! the confirmation a first click arms, and the merge a second click runs
//! through its own [`pr_actions::Actions`] worker, apart from the Git menu's,
//! which follows the focused branch. Every merge is the user's click on a
//! pull request the app sees open, green, and free of conflicts.

use crate::{
    SheprdWindow,
    i18n::fl,
    pr_actions::{self, Action, Landing, Target},
    pull_request::{MergeState, Outcome, PullRequest, State},
    window::Flash,
};
use gpui::{Context, Window};
use std::time::{Duration, Instant};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// How long an armed confirmation waits for its second click.
pub(crate) const CONFIRM_FOR: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct RailMerge {
    actions: pr_actions::Actions,
    confirm: Option<Confirm>,
    /// The pull request the running or last merge is for.
    url: Option<String>,
}

/// A merge button's first click, waiting for its second.
struct Confirm {
    button: String,
    until: Instant,
}

/// How a merge button shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MergeButton {
    /// Clickable to arm the confirmation.
    Ready,
    /// Armed: the next click merges.
    Confirm,
    /// A merge of it is running.
    Merging,
    /// Not open, not green, conflicting, or unknown.
    Blocked,
}

/// Whether `pr` can be merged now: open, not a draft, every check passed (or
/// none reported), and GitHub says it merges cleanly.
pub(crate) fn ready(pr: &PullRequest) -> bool {
    pr.state == State::Open
        && !pr.is_draft
        && pr.merge_state_status == MergeState::Clean
        && matches!(pr.checks_outcome(), None | Some(Outcome::Passed))
}

/// What merging `pr` sends: its merge queue when its base has one, else the
/// first method the repository allows, in GitHub's own order.
fn merge_action(pr: &PullRequest) -> Option<Action> {
    if pr.merge_queue {
        return Some(Action::Land(Landing::Queue));
    }
    pr.merge_methods.first().copied().map(Action::Merge)
}

impl RailMerge {
    /// How button `button`, which merges `pr` (`None` when the app has not
    /// looked it up), shows at `now`.
    pub(crate) fn button(
        &self,
        button: &str,
        url: &str,
        pr: Option<&PullRequest>,
        now: Instant,
    ) -> MergeButton {
        if self.actions.running().is_some() && self.url.as_deref() == Some(url) {
            return MergeButton::Merging;
        }
        if !pr.is_some_and(ready) {
            return MergeButton::Blocked;
        }
        match &self.confirm {
            Some(confirm) if confirm.button == button && now < confirm.until => {
                MergeButton::Confirm
            }
            _ => MergeButton::Ready,
        }
    }

    /// Arms button `button`'s confirmation until [`CONFIRM_FOR`] from `now`.
    fn arm(&mut self, button: &str, now: Instant) {
        self.confirm = Some(Confirm {
            button: button.to_owned(),
            until: now + CONFIRM_FOR,
        });
    }

    /// Whether button `button` was armed and still is at `now`; it is
    /// disarmed either way.
    fn take_confirmed(&mut self, button: &str, now: Instant) -> bool {
        self.confirm
            .take()
            .is_some_and(|confirm| confirm.button == button && now < confirm.until)
    }
}

impl SheprdWindow {
    /// A click on agent rail button `button` that merges the pull request at
    /// `url`: the first arms it, the second, within [`CONFIRM_FOR`], merges.
    pub(crate) fn click_rail_merge(
        &mut self,
        button: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let shown = {
            let pr = self.menu.pr_cache.by_url(url);
            self.rail_merge.button(button, url, pr.as_deref(), now)
        };
        match shown {
            MergeButton::Merging => {}
            MergeButton::Blocked => {
                self.show_flash(Flash::warning(fl!("chat-rail-merge-not-ready")), cx);
            }
            MergeButton::Ready => {
                self.rail_merge.arm(button, now);
                // Redraw once the confirmation lapses, so it does not linger.
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(CONFIRM_FOR).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            MergeButton::Confirm => {
                if self.rail_merge.take_confirmed(button, now) {
                    self.start_rail_merge(url, cx);
                }
            }
        }
        cx.notify();
    }

    /// Merges the pull request at `url`, checked once more to be ready.
    fn start_rail_merge(&mut self, url: &str, cx: &mut Context<Self>) {
        let result = (|| -> crate::Result<()> {
            let pr = self
                .menu
                .pr_cache
                .by_url(url)
                .filter(|pr| ready(pr))
                .map(|pr| pr.clone())
                .ok_or(pr_actions::Error::MergeChanged)?;
            let action = merge_action(&pr).ok_or(pr_actions::Error::MergeMethod)?;
            let target = Target::try_from(&pr)?;
            let token = self
                .pr_tokens()
                .and_then(|tokens| tokens.for_owner(&target.server, &target.owner).cloned())
                .ok_or(sheprd_github::Error::Authentication)?;
            self.rail_merge.actions.track(Some(target));
            self.rail_merge.url = Some(pr.url.clone());
            Ok(self
                .rail_merge
                .actions
                .start(action, &pr.merge_methods, token)?)
        })();
        match result {
            Ok(()) => self.show_flash(
                Flash::hint(fl!("chat-rail-merge-started", url = safe(url))),
                cx,
            ),
            Err(error) => self.show_flash(
                Flash::warning(fl!("chat-rail-merge-failed", error = error.to_string())),
                cx,
            ),
        }
    }

    /// Drains the rail's merge worker; says how a finished merge went.
    /// Called from the window's poll task.
    pub(crate) fn update_rail_merge(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.rail_merge.actions.poll();
        if self.rail_merge.actions.take_settled() {
            let flash = match (
                self.rail_merge.actions.outcome(),
                self.rail_merge.actions.error(),
            ) {
                (Some(outcome), _) => Flash::success(outcome.message.clone()),
                (None, Some(error)) => {
                    Flash::warning(fl!("chat-rail-merge-failed", error = error.to_owned()))
                }
                (None, None) => return true,
            };
            self.show_flash(flash, cx);
            return true;
        }
        changed
    }
}

/// A pull request's address as a message quotes it.
fn safe(url: &str) -> String {
    crate::notifications::safe_text(url, 200)
}
