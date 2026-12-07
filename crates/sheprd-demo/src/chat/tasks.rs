//! Chats for generated projects: one row each of what an agent is asked to
//! do, and the turn it makes of it from a common pattern. Every name and
//! file is invented.

use super::Step;
use sheprd_chat_protocol::{PlanStatus, ToolContent, ToolKind};

/// One generated chat: the agent's display name and the name it reports,
/// its task, the file it works in, and whether it stops to ask first.
pub(crate) struct Task {
    pub(crate) agent: &'static str,
    pub(crate) app: &'static str,
    pub(crate) title: &'static str,
    file: &'static str,
    asks: bool,
}

const fn task(
    agent: &'static str,
    app: &'static str,
    title: &'static str,
    file: &'static str,
    asks: bool,
) -> Task {
    Task {
        agent,
        app,
        title,
        file,
        asks,
    }
}

pub(crate) const TASKS: [Task; 12] = [
    task(
        "Claude",
        "claude",
        "Add pagination to the orders API",
        "src/orders/list.rs",
        false,
    ),
    task(
        "Codex",
        "codex",
        "Cache search results for an hour",
        "search/cache.go",
        true,
    ),
    task(
        "Copilot",
        "copilot",
        "Fix the flaky upload test",
        "tests/upload.spec.ts",
        false,
    ),
    task(
        "OpenCode",
        "opencode",
        "Move settings to the new form kit",
        "app/settings/Form.tsx",
        false,
    ),
    task(
        "Pi",
        "pi",
        "Add retries to the webhook sender",
        "webhooks/send.py",
        true,
    ),
    task(
        "Kimi",
        "kimi",
        "Write the 2.0 migration guide",
        "docs/migrate-2.md",
        false,
    ),
    task(
        "Claude",
        "claude",
        "Speed up the dashboard query",
        "analytics/queries.sql",
        true,
    ),
    task(
        "Codex",
        "codex",
        "Split the payments module",
        "payments/mod.rs",
        false,
    ),
    task(
        "Copilot",
        "copilot",
        "Add dark mode to the email templates",
        "emails/base.html",
        false,
    ),
    task(
        "OpenCode",
        "opencode",
        "Type the SDK's error responses",
        "sdk/errors.ts",
        false,
    ),
    task(
        "Pi",
        "pi",
        "Rotate the CDN signing keys",
        "infra/cdn.tf",
        true,
    ),
    task(
        "Claude",
        "claude",
        "Add an audit log for admin actions",
        "admin/audit.rb",
        false,
    ),
];

impl Task {
    /// The earlier turn: the agent was asked where the work lives.
    pub(crate) fn history(&self) -> Vec<(&'static str, Vec<Step>)> {
        vec![(
            "Where should this change go?",
            vec![
                Step::Tool {
                    kind: ToolKind::Search,
                    title: "Search the codebase",
                    content: text(self.file),
                },
                Step::Say(
                    "Most of it belongs in one file; I'll start there and keep the change small.",
                ),
            ],
        )]
    }

    /// The turn under way when the demo opens.
    pub(crate) fn opening(&self) -> Vec<Step> {
        let mut steps = vec![
            Step::Plan(vec![
                ("Read the code involved", PlanStatus::Completed),
                ("Make the change", PlanStatus::InProgress),
                ("Run the tests", PlanStatus::Pending),
            ]),
            Step::Think(
                "The smallest change that does it touches one file; the tests around it already cover the edges.",
            ),
            Step::Tool {
                kind: ToolKind::Read,
                title: "Read the file",
                content: text(self.file),
            },
            Step::Tool {
                kind: ToolKind::Edit,
                title: "Edit the file",
                content: vec![ToolContent::Diff {
                    new: "// The new code, made up for the demo.\n".to_owned(),
                    old: Some("// The old code.\n".to_owned()),
                    path: self.file.to_owned(),
                }],
            },
        ];
        if self.asks {
            steps.push(Step::Ask {
                title: "Run the change against the staging environment",
            });
        }
        steps.extend([
            Step::Tool {
                kind: ToolKind::Execute,
                title: "Run the tests",
                content: text("42 passed, 0 failed"),
            },
            Step::Plan(vec![
                ("Read the code involved", PlanStatus::Completed),
                ("Make the change", PlanStatus::Completed),
                ("Run the tests", PlanStatus::Completed),
            ]),
            Step::Say("Done: the change is in and every test passes. Nothing ran for real; this is the demo."),
        ]);
        steps
    }
}

fn text(text: &str) -> Vec<ToolContent> {
    vec![ToolContent::Text {
        text: text.to_owned(),
    }]
}
