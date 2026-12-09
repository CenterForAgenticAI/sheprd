//! The `rail-panels`, `rail-panels-customize`, and `rail-panels-empty` preview
//! cases: native screenshots of the enriched GitHub PR stats, agent-authored
//! `RailPanel` components, `Sections` customize/reorder panel, and the
//! on-demand empty sidebar.

use sheprd_chat_protocol::{
    Entry, EntryId, EntryKind, PlanEntry, PlanPriority, PlanStatus, PullRequest, PullRequestAction,
    RailAction, RailBadge, RailButton, RailCheckItem, RailComponent, RailKvRow, RailListItem,
    RailMetric, RailPanel, RailProgress, RailStat, RailTone, Tool, ToolContent, ToolKind,
    ToolStatus, Transcript,
};

const REPO: &str = "sheprd-labs/sheprd"; // i18n: data

pub(super) fn apply(transcript: &mut Transcript, case: &str) {
    if case == "rail-panels-empty" {
        transcript.entries.clear();
        return;
    }
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                guest: None,
                text: "Verify the release checklist, summarize PR #2050 stats, and post live status panels in the right sidebar.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(Tool {
                call_id: "edit-rail".into(), // i18n: data
                content: vec![ToolContent::Diff {
                    path: "/work/crates/sheprd-gpui/src/chat/view/rail/components.rs".into(), // i18n: data
                    old: Some("pub(super) fn render_stat_strip() {}\n".into()), // i18n: data
                    new: "pub(super) fn render_stat_strip(items: &[RailStat]) {}\n".into(), // i18n: data
                }],
                kind: ToolKind::Edit,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Edit components.rs".into(), // i18n: data
            }),
        },
        Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "Published **Release readiness** and **Code review** panels to the right sidebar via `sheprd-rail` MCP. GitHub PR #2050 shows commits, comments, unresolved review threads, CI checks, and diff stats. Drag any section title to reorder or open **Sections** to toggle visibility.".into(), // i18n: data
            },
        },
    ];
    transcript.plan = vec![
        PlanEntry {
            content: "Add bounded RailPanel wire types and MCP server".into(), // i18n: data
            priority: PlanPriority::High,
            status: PlanStatus::Completed,
        },
        PlanEntry {
            content: "Render enriched GitHub PR stats and section drag-and-drop".into(), // i18n: data
            priority: PlanPriority::High,
            status: PlanStatus::Completed,
        },
        PlanEntry {
            content: "Capture native dark and light screenshots for PR #2050".into(), // i18n: data
            priority: PlanPriority::Medium,
            status: PlanStatus::InProgress,
        },
    ];
    transcript.pull_requests = PullRequest::new(
        REPO,
        2050,
        vec![PullRequestAction::Pushed, PullRequestAction::Created],
    )
    .into_iter()
    .collect();
    transcript.rail_panels = vec![
        RailPanel {
            id: "release-readiness".into(),    // i18n: data
            title: "Release readiness".into(), // i18n: data
            icon: None,
            badge: Some(RailBadge {
                text: "4/5".into(), // i18n: data
                tone: RailTone::Accent,
            }),
            pinned: true,
            below_header: None,
            body: vec![
                RailComponent::Progress(RailProgress {
                    id: Some("suite".into()),                 // i18n: data
                    label: Some("Verification suite".into()), // i18n: data
                    value: Some(80),
                    max: 100,
                    caption: Some("4 / 5 gates".into()), // i18n: data
                    tone: RailTone::Success,
                    indeterminate: false,
                    segments: Vec::new(),
                }),
                RailComponent::Grid {
                    cols: 2,
                    items: vec![
                        RailMetric {
                            label: "Unit tests".into(), // i18n: data
                            value: "419".into(),        // i18n: data
                            delta: Some("pass".into()), // i18n: data
                            tone: RailTone::Success,
                        },
                        RailMetric {
                            label: "File ceiling".into(), // i18n: data
                            value: "776 ln".into(),       // i18n: data
                            delta: Some("< 1k".into()),   // i18n: data
                            tone: RailTone::Accent,
                        },
                    ],
                },
                RailComponent::Checklist {
                    id: Some("gates".into()), // i18n: data
                    items: vec![
                        RailCheckItem {
                            id: "fmt".into(),                        // i18n: data
                            label: "cargo fmt & keep-sorted".into(), // i18n: data
                            checked: true,
                            detail: None,
                            badge: Some(RailBadge {
                                text: "ok".into(), // i18n: data
                                tone: RailTone::Success,
                            }),
                            interactive: true,
                        },
                        RailCheckItem {
                            id: "i18n".into(),                          // i18n: data
                            label: "Fluent l10n keys validated".into(), // i18n: data
                            checked: true,
                            detail: Some("17,615 messages across 807 files".into()), // i18n: data
                            badge: None,
                            interactive: true,
                        },
                        RailCheckItem {
                            id: "qa".into(),                                        // i18n: data
                            label: "Attach native dark & light screenshots".into(), // i18n: data
                            checked: false,
                            detail: None,
                            badge: Some(RailBadge {
                                text: "now".into(), // i18n: data
                                tone: RailTone::Warning,
                            }),
                            interactive: true,
                        },
                    ],
                },
                RailComponent::Actions {
                    buttons: vec![
                        RailButton {
                            label: "Merge PR".into(), // i18n: data
                            tone: RailTone::Success,
                            action: RailAction::MergePullRequest {
                                url: PullRequest::url_of(REPO, 2050),
                            },
                            when: vec![sheprd_chat_protocol::RailWhen::PrReady {
                                url: PullRequest::url_of(REPO, 2050),
                            }],
                        },
                        RailButton {
                            label: "Fix this".into(), // i18n: data
                            tone: RailTone::Danger,
                            action: RailAction::Send {
                                prompt: "Re-run the verification suite and fix what fails".into(), // i18n: data
                            },
                            when: Vec::new(),
                        },
                        RailButton {
                            label: "Copy SHA".into(), // i18n: data
                            tone: RailTone::Normal,
                            action: RailAction::Copy {
                                text: "bc17baf81".into(), // i18n: data
                            },
                            when: Vec::new(),
                        },
                    ],
                },
            ],
        },
        RailPanel {
            id: "review-signals".into(), // i18n: data
            title: "Code review".into(), // i18n: data
            icon: None,
            badge: Some(RailBadge {
                text: "4/5".into(), // i18n: data
                tone: RailTone::Success,
            }),
            pinned: false,
            below_header: None,
            body: vec![
                RailComponent::Score {
                    id: Some("confidence".into()),          // i18n: data
                    label: Some("Confidence score".into()), // i18n: data
                    value: 4,
                    max: 5,
                    tone: RailTone::Success,
                    hint: Some("Ready after 1 check".into()), // i18n: data
                },
                RailComponent::StatStrip {
                    items: vec![
                        RailStat {
                            icon: None,
                            label: "27 files".into(), // i18n: data
                            tone: RailTone::Normal,
                        },
                        RailStat {
                            icon: None,
                            label: "0 unwrap".into(), // i18n: data
                            tone: RailTone::Success,
                        },
                        RailStat {
                            icon: None,
                            label: "rev 10".into(), // i18n: data
                            tone: RailTone::Purple,
                        },
                    ],
                },
                RailComponent::Kv {
                    rows: vec![
                        RailKvRow {
                            key: "Protocol".into(),          // i18n: data
                            value: "sheprd-chat v10".into(), // i18n: data
                            mono: true,
                            copy: true,
                            url: None,
                            badge: None,
                        },
                        RailKvRow {
                            key: "MCP server".into(),    // i18n: data
                            value: "sheprd-rail".into(), // i18n: data
                            mono: true,
                            copy: false,
                            url: None,
                            badge: Some(RailBadge {
                                text: "stdio".into(), // i18n: data
                                tone: RailTone::Accent,
                            }),
                        },
                    ],
                },
                RailComponent::List {
                    id: None,
                    items: vec![RailListItem {
                        title: "rail/controls.rs".into(), // i18n: data
                        subtitle: Some("Extracted interactive controls (354 lines)".into()), // i18n: data
                        value: Some("354".into()), // i18n: data
                        dot: RailTone::Success,
                        badge: None,
                        spark: Some(35),
                        mono: true,
                        action: None,
                    }],
                },
            ],
        },
    ];
}

#[cfg(feature = "mockup")]
pub(super) fn seed(cache: &mut crate::pull_request::Cache) {
    use crate::pull_request::{Input, State, green_fixture};
    let Ok(mut pr) = green_fixture() else {
        return;
    };
    pr.number = 2050;
    pr.url = PullRequest::url_of(REPO, 2050);
    pr.title = "Agent right-sidebar panels, reordering, and PR stats".into(); // i18n: data
    pr.state = State::Open;
    pr.is_draft = false;
    pr.additions = 3120;
    pr.deletions = 184;
    pr.changed_files = 27;
    pr.commits_count = 6;
    pr.comments_count = 9;
    pr.review_threads_total = 4;
    pr.review_threads_unresolved = 2;
    let input = Input {
        checkout: None,
        repo_key: Some("/preview/.git".into()),  // i18n: data
        branch: "feat/agent-rail-panels".into(), // i18n: data
    };
    cache.seed(input, pr, std::time::Instant::now());
}
