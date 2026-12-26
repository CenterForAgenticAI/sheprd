//! A pull request another computer looked up and reported, such as a saved
//! SSH device's daemon telling what its own accounts read of its
//! checkouts. The report says how it stands, not why, so the value carries
//! only what reproduces that standing: its badge, link, title, head
//! commit, base, and size match the device's, and its checks and reviews
//! stay unknown here. A reporter too old to send the base and size leaves
//! them unknown: an empty base, which [`PullRequest::has_details`] reads.

use super::{MergeState, PullRequest, SavedPullRequest, State, Tone};

/// What a report says of one pull request.
pub struct Reported<'a> {
    pub number: u64,
    pub url: &'a str,
    pub title: &'a str,
    /// `Unknown` from a reporter too old to say; its tone then decides.
    pub state: State,
    pub tone: Tone,
    /// The checkout's branch, which the pull request's head is.
    pub branch: &'a str,
    /// The commit its head is at; empty when the reporter did not say.
    pub head_oid: &'a str,
    /// Its base branch and size, when the reporter said.
    pub details: Option<ReportedDetails<'a>>,
}

/// A reported pull request's base branch and size.
pub struct ReportedDetails<'a> {
    pub base: &'a str,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
}

impl PullRequest {
    /// A pull request whose [`PullRequest::tone`] is the reported one.
    pub fn reported(report: &Reported<'_>) -> Self {
        let state = match (report.state, report.tone) {
            (State::Unknown, Tone::Merged) => State::Merged,
            (State::Unknown, _) => State::Open,
            (state, _) => state,
        };
        let details = report.details.as_ref();
        let mut pr = SavedPullRequest {
            number: report.number,
            url: report.url.to_owned(),
            title: report.title.to_owned(),
            state,
            is_draft: false,
            head_ref_name: report.branch.to_owned(),
            base_ref_name: details.map_or_else(String::new, |details| details.base.to_owned()),
            additions: details.map_or(0, |details| details.additions),
            deletions: details.map_or(0, |details| details.deletions),
            changed_files: details.map_or(0, |details| details.changed_files),
        }
        .to_pull_request();
        report.head_oid.clone_into(&mut pr.head_ref_oid);
        if state == State::Open {
            match report.tone {
                // Unknown here too, whether the reporter could not tell or,
                // before drafts took their standing's tone, it was a draft.
                Tone::Muted => pr.state = State::Unknown,
                Tone::Queued => pr.is_in_merge_queue = true,
                Tone::Ready => pr.merge_state_status = MergeState::Clean,
                Tone::Held => pr.merge_state_status = MergeState::Blocked,
                Tone::Attention => pr.merge_state_status = MergeState::Dirty,
                // An undecided merge state waits, as GitHub's own does.
                Tone::Waiting => pr.merge_state_status = MergeState::Unknown,
                Tone::Merged => pr.state = State::Merged,
            }
        }
        pr
    }

    /// Whether its base and size are known: a reported one may not say.
    pub fn has_details(&self) -> bool {
        !self.base_ref_name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_pull_request_keeps_its_tone() {
        for state in [State::Unknown, State::Open, State::Closed, State::Merged] {
            for tone in [
                Tone::Attention,
                Tone::Held,
                Tone::Merged,
                Tone::Queued,
                Tone::Ready,
                Tone::Waiting,
                Tone::Muted,
            ] {
                let pr = PullRequest::reported(&Reported {
                    number: 7,
                    url: "https://github.com/acme/api/pull/7",
                    title: "Fix it",
                    state,
                    tone,
                    branch: "fix",
                    head_oid: "",
                    details: None,
                });
                // A closed or merged one shows its lifecycle whatever the tone.
                let expected = match state {
                    State::Closed => Tone::Attention,
                    State::Merged => Tone::Merged,
                    _ => tone,
                };
                assert_eq!(pr.tone(), expected, "{state:?} {tone:?}");
                assert_eq!(pr.number, 7);
                assert_eq!(pr.title, "Fix it");
                assert_eq!(pr.head_ref_name, "fix");
                assert!(!pr.has_details());
            }
        }
    }

    #[test]
    fn a_reported_pull_request_keeps_its_head_base_and_size() {
        let pr = PullRequest::reported(&Reported {
            number: 7,
            url: "https://github.com/acme/api/pull/7",
            title: "Fix it",
            state: State::Merged,
            tone: Tone::Merged,
            branch: "fix",
            head_oid: "0123456789abcdef0123456789abcdef01234567",
            details: Some(ReportedDetails {
                base: "main",
                additions: 12,
                deletions: 3,
                changed_files: 2,
            }),
        });
        assert!(pr.has_details());
        assert_eq!(pr.base_ref_name, "main");
        assert_eq!((pr.additions, pr.deletions, pr.changed_files), (12, 3, 2));
        assert_eq!(pr.head_ref_oid, "0123456789abcdef0123456789abcdef01234567");
    }
}
