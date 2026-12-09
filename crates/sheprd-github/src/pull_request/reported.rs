//! A pull request another computer looked up and reported, such as a saved
//! SSH device's daemon telling what its own accounts read of its
//! checkouts. The report says how it stands, not why, so the value carries
//! only what reproduces that standing: its badge, link, and title match
//! the device's, and its checks and reviews stay unknown here.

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
}

impl PullRequest {
    /// A pull request whose [`PullRequest::tone`] is the reported one.
    pub fn reported(report: &Reported<'_>) -> Self {
        let state = match (report.state, report.tone) {
            (State::Unknown, Tone::Merged) => State::Merged,
            (State::Unknown, _) => State::Open,
            (state, _) => state,
        };
        let mut pr = SavedPullRequest {
            number: report.number,
            url: report.url.to_owned(),
            title: report.title.to_owned(),
            state,
            is_draft: false,
            head_ref_name: report.branch.to_owned(),
            base_ref_name: String::new(),
            additions: 0,
            deletions: 0,
            changed_files: 0,
        }
        .to_pull_request();
        if state == State::Open {
            match report.tone {
                Tone::Muted => pr.is_draft = true,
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
            }
        }
    }
}
