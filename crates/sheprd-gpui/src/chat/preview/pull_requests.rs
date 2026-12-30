//! The `pull-requests` and `pull-requests-before` cases: an agent that
//! pushed a branch, opened a pull request, and merged and commented on
//! others, with the rail open. The first lists them in the rail's Pull
//! requests section, above the file it changed; the second is the same chat without that list.
//! With the `mockup` feature, the app's pull request lookups know three of
//! them, so their rows show titles and badge colors; the fourth, reviewed
//! on an enterprise managed user's fork, shows as one no lookup knows.
//! `pull-requests-ci` runs the chat in a checkout of the default branch,
//! whose CI the rail shows above them: one check failed, one still runs.
//! `pull-requests-ready` is `pull-requests` with the branch's own pull
//! request green and clean, so the rail offers to merge it now.
//! `pull-requests-auto` has merge when ready on for its failing one, with
//! the failure already sent to the agent.
//! `pull-requests-getting-ready` has the agent getting that one and another
//! ready, and `-folded` the same with the section folded.
//! `pull-requests-description` reads its description over the chat, and
//! `pull-requests-tab` in the rail's own tab.

use sheprd_chat_protocol::{
    Entry, EntryId, EntryKind, PullRequest, PullRequestAction, RailAction, RailBadge,
    RailComponent, RailListItem, RailPanel, RailProgress, RailTone, Tool, ToolContent, ToolKind,
    ToolStatus, Transcript,
    prs_ready::{PANEL_ID, State as Ready},
};

const REPO: &str = "sheprd-labs/sheprd"; // i18n: data
/// A fork owned by an enterprise managed user, whose name ends in a
/// `_shortcode`.
const FORK: &str = "mona_octocorp/sheprd"; // i18n: data

fn shell(id: u64, call: &str, title: &str, output: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: call.into(),
            content: vec![ToolContent::Text {
                text: output.into(),
            }],
            kind: ToolKind::Execute,
            locations: Vec::new(),
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: title.into(),
        }),
    }
}

/// The conversation, and except in `pull-requests-before` the pull requests
/// it worked on; `pull-requests-ci` runs it on the default branch.
pub(super) fn apply(transcript: &mut Transcript, case: &str) {
    let listed = case != "pull-requests-before";
    if case == "pull-requests-ci" {
        on_main(transcript);
    }
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User { guest: None,
                text: "Ship the rail section, merge the follow-up once CI passes, and answer the review on the docs PR.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        shell(2, "push", "`git push -u origin feat/chat-rail-pull-requests`", "To github.com:sheprd-labs/sheprd.git\n * [new branch] feat/chat-rail-pull-requests"), // i18n: data
        shell(3, "create", "`gh pr create --fill`", "https://github.com/sheprd-labs/sheprd/pull/1455"), // i18n: data
        shell(4, "merge", "`gh pr merge 1452 --squash --repo sheprd-labs/sheprd`", "✓ Squashed and merged pull request sheprd-labs/sheprd#1452"), // i18n: data
        shell(5, "comment", "`gh pr comment 1440 --body-file reply.md`", "https://github.com/sheprd-labs/sheprd/pull/1440#issuecomment-1"), // i18n: data
        Entry {
            id: EntryId(6),
            kind: EntryKind::Tool(Tool {
                call_id: "edit".into(),
                content: vec![ToolContent::Diff {
                    path: "/work/crates/sheprd-gpui/src/chat/view/rail.rs".into(), // i18n: data
                    old: Some("work\nplan\nfiles\n".into()), // i18n: data
                    new: "pulls\nwork\nplan\nfiles\n".into(), // i18n: data
                }],
                kind: ToolKind::Edit,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Edit rail.rs".into(), // i18n: data
            }),
        },
        Entry {
            id: EntryId(7),
            kind: EntryKind::Agent {
                text: "Opened #1455, merged #1452, and answered the review on #1440. The rail shows this branch's pull request, then the others this chat mentions.".into(), // i18n: data
            },
        },
    ];
    if !listed {
        return;
    }
    if case.starts_with("pull-requests-getting-ready") {
        transcript.rail_panels = vec![getting_ready()];
    }
    let pull =
        |number, actions: &[PullRequestAction]| PullRequest::new(REPO, number, actions.to_vec());
    transcript.pull_requests = [
        PullRequest::new(FORK, 1436, vec![PullRequestAction::Reviewed]),
        pull(1431, &[PullRequestAction::Viewed]),
        pull(1440, &[PullRequestAction::Commented]),
        pull(1452, &[PullRequestAction::Merged]),
        pull(
            1455,
            &[PullRequestAction::Pushed, PullRequestAction::Created],
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
}

/// The panel the chat program draws while the agent gets #1455 and #1440
/// ready.
fn getting_ready() -> RailPanel {
    let row = |title: &str, value: Option<&str>, dot: RailTone, number: Option<u64>| RailListItem {
        title: title.into(),
        subtitle: None,
        dot,
        value: value.map(Into::into),
        spark: None,
        badge: None,
        action: number.map(|number| RailAction::OpenUrl {
            url: PullRequest::url_of(REPO, number),
        }),
        mono: false,
    };
    let list = |number: u64, ci: &str, tone: RailTone| RailComponent::List {
        id: None,
        items: vec![
            row(&format!("{REPO}#{number}"), None, tone, Some(number)),
            row("CI", Some(ci), tone, None), // i18n: data
            row("Review", Some("5/5"), RailTone::Success, None), // i18n: data
            row("Conflicts", Some("None"), RailTone::Success, None), // i18n: data
        ],
    };
    RailPanel {
        id: PANEL_ID.into(),
        title: "Get PRs ready".into(), // i18n: data
        icon: None,
        badge: Some(RailBadge {
            text: Ready::On.badge().into(),
            tone: RailTone::Accent,
        }),
        pinned: true,
        below_header: Some(RailProgress {
            value: Some(1),
            max: 2,
            ..Default::default()
        }),
        body: vec![
            list(1455, "2 of 24 failed", RailTone::Danger), // i18n: data
            list(1440, "24 passed", RailTone::Success),     // i18n: data
        ],
    }
}

/// What the app's lookups know of three of them: the branch's own, open
/// with failed CI and its jobs' steps, one merged, and one a draft; and for
/// `pull-requests-ci`, the default branch's CI.
#[cfg(feature = "mockup")]
pub(super) fn seed(view: &mut crate::SheprdWindow, pane: &str, case: &str, cx: &mut gpui::App) {
    seed_description(cx);
    if case == "pull-requests-tab"
        && let Some(chat) = view.chats.pane_mut(pane)
    {
        chat.rail_state.tabs.front = crate::chat::rail_tabs::Front::PullRequest;
    }
    if case == "pull-requests-ci" {
        seed_main_ci(&mut view.main_ci);
    }
    if case.ends_with("-folded")
        && let Some(pane) = view.chats.pane_mut(pane)
    {
        let section = crate::chat::rail_folds::RailSection::PullRequests;
        pane.rail_folds.toggle(section, crate::motion::now());
    }
    use crate::pull_request::{Input, State, ci_fixture, fixture};
    crate::chat::ci_steps::seed_fixture(&mut view.ci_steps);
    const OPEN: &str = "Chat rail: list the pull requests an agent works on"; // i18n: data
    const MERGED: &str = "Keep the composer's draft across reconnects"; // i18n: data
    const DRAFT: &str = "Document the Pull requests section"; // i18n: data
    let known = [
        (1455, OPEN, State::Open, false),
        (1452, MERGED, State::Merged, false),
        (1440, DRAFT, State::Open, true),
    ];
    let now = std::time::Instant::now();
    for (number, title, state, draft) in known {
        let pr = if number == 1455
            && matches!(
                case,
                "pull-requests-ready" | "pull-requests-description" | "pull-requests-tab"
            ) {
            crate::pull_request::green_fixture()
        } else if state == State::Open && !draft {
            ci_fixture()
        } else {
            fixture()
        };
        let Ok(mut pr) = pr else {
            return;
        };
        pr.number = number;
        pr.url = PullRequest::url_of(REPO, number);
        pr.title = title.into();
        pr.state = state;
        pr.is_draft = draft;
        if number == 1455 {
            if case == "pull-requests-auto" {
                view.rail_merge.seed_preview_auto(pane, &pr);
            }
            if matches!(
                case,
                "pull-requests" | "pull-requests-auto" | "pull-requests-ci"
            ) {
                pr.review_decision = crate::pull_request::ReviewDecision::ChangesRequested;
                pr.review_threads_unresolved = 2;
                view.seed_rail_reviewers(&pr.url);
            }
            view.seed_chat_own_pull_request(pane, pr);
            // Work still waiting for a commit, as the sidebar's pencil says.
            if case == "pull-requests" {
                view.seed_chat_uncommitted(pane);
            }
            continue;
        }
        let input = Input {
            checkout: None,
            repo_key: Some("/preview/.git".into()),
            branch: format!("preview-{number}"),
        };
        view.menu.pr_cache.seed(input, pr, now);
    }
}

/// The checkout `pull-requests-ci` runs in, on the default branch.
const MAIN_CHECKOUT: &str = "/projects/sheprd"; // i18n: data

/// Runs the chat in [`MAIN_CHECKOUT`].
fn on_main(transcript: &mut Transcript) {
    transcript.session = Some(sheprd_chat_protocol::SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some(MAIN_CHECKOUT.into()),
        id: "preview-main".into(), // i18n: data
        title: None,
    });
}

/// What the default branch's CI read found for [`MAIN_CHECKOUT`].
#[cfg(feature = "mockup")]
fn seed_main_ci(ci: &mut crate::chat::main_ci::MainCi) {
    use sheprd_github::pull_request::{Outcome, branch_fixture};
    let checks = branch_fixture(
        "main",
        &[
            ("Rust checks (macos-26)", Outcome::Passed), // i18n: data
            ("Rust checks (ubuntu-24.04)", Outcome::Failed), // i18n: data
            ("iOS build", Outcome::Pending),             // i18n: data
            ("Android tests and APK build", Outcome::Passed), // i18n: data
            ("Workflow Security", Outcome::Passed),      // i18n: data
        ],
    );
    ci.seed(MAIN_CHECKOUT, checks);
}

/// The pull request the previews read the description of.
#[cfg(feature = "mockup")]
const DESCRIBED: u64 = 1455;

/// Its description, with two pictures made here: nothing is fetched.
#[cfg(feature = "mockup")]
fn seed_description(cx: &mut gpui::App) {
    use crate::chat::pr_descriptions::Descriptions;
    // i18n: data
    const BODY: &str = include_str!("pull_requests/description.md");
    let url = PullRequest::url_of(REPO, DESCRIBED);
    Descriptions::seed(&url, BODY, cx);
    for (name, wide) in [("before", false), ("after", true)] {
        let src = format!("https://github.com/{REPO}/raw/preview/{name}.png");
        Descriptions::seed_picture(&url, &src, &screenshot(wide), cx);
    }
}

/// Opens the description over the chat, as a click on its title does.
#[cfg(feature = "mockup")]
pub(super) fn open(
    view: &mut crate::SheprdWindow,
    pane: &str,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<crate::SheprdWindow>,
) {
    let url = PullRequest::url_of(REPO, DESCRIBED);
    view.open_pr_description(pane, &url, window, cx);
}

/// A drawing of a chat window as PNG, its rail listing pull requests or not.
#[cfg(feature = "mockup")]
fn screenshot(rail: bool) -> Vec<u8> {
    const SIZE: (u32, u32) = (1_200, 720);
    let ink = |x: u32, y: u32| {
        let line = |from: u32, to: u32, every: u32| x > from && x < to && y > 60 && y % every < 10;
        match (x, y) {
            (_, 0..40) => [224, 226, 232],
            (0..220, _) if line(24, 180, 34) => [150, 155, 168],
            (0..220, _) => [238, 239, 243],
            (900.., _) if rail && line(924, 1_160, 44) => [38, 139, 130],
            (900.., _) if rail => [244, 245, 248],
            _ if line(260, if rail { 860 } else { 1_120 }, 40) => [96, 102, 118],
            _ => [255, 255, 255],
        }
    };
    let pixels = image::RgbImage::from_fn(SIZE.0, SIZE.1, |x, y| image::Rgb(ink(x, y)));
    let mut bytes = std::io::Cursor::new(Vec::new());
    if let Err(error) = pixels.write_to(&mut bytes, image::ImageFormat::Png) {
        tracing::warn!(%error, "Cannot draw a preview picture");
    }
    bytes.into_inner()
}
