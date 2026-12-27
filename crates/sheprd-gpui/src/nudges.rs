//! What GitHub webhooks say changed, passed on to the caches that show it:
//! the pull request lookups, the chat rail's reads, the default branch's CI,
//! and Greptile's reviews. Each only makes a read it would do anyway due
//! sooner; a failed read or a rate limit keeps its own wait.
use crate::SheprdWindow;
use sheprd_chat_protocol::nudge::{Nudge, Reader};
use std::time::Instant;

/// The nudges the automation daemon leaves on this computer. Tests read none.
pub(crate) fn reader() -> Reader {
    if cfg!(test) {
        return Reader::default();
    }
    sheprd_chat_protocol::nudge::directory().map_or_else(Reader::default, |dir| Reader::new(&dir))
}

impl SheprdWindow {
    /// Takes the nudges sent since the last look, at most one look a second.
    pub(crate) fn take_nudges(&mut self) {
        let now = Instant::now();
        for sent in self.nudges.poll(now) {
            self.take_nudge(sent.seq, &sent.nudge, now);
        }
    }

    fn take_nudge(&mut self, seq: u64, nudge: &Nudge, now: Instant) {
        self.menu.pr_cache.nudge(
            seq,
            |input, repo, pr| {
                pr.is_some_and(|pr| nudge.about_pull(&pr.url, &pr.head_ref_oid))
                    || nudge.opened_from(&input.branch, repo, pr.map(|pr| pr.url.as_str()))
            },
            now,
        );
        self.rail_pulls.nudge(nudge);
        self.main_ci.nudge(nudge);
        #[cfg(feature = "reviews")]
        self.review_services.nudge(nudge);
    }
}
