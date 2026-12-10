//! What the demo's chats say: the conversation before the demo began, the
//! turn each one is in, and the replies a prompt gets. Every name and file
//! is invented.

use super::{
    Step,
    tasks::{TASKS, Task},
};
use sheprd_chat_protocol::{
    ActivityKind, Change, PlanStatus, PullRequest, PullRequestAction, RailBadge, RailComponent,
    RailListItem, RailPanel, RailProgress, RailTone, ToolContent, ToolKind,
};

/// One chat's conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Story {
    /// Claude adding rate limits to a login endpoint.
    RateLimits,
    /// Codex migrating billing tables, asking before it touches the database.
    Billing,
    /// A generated project's chat: [`super::tasks::TASKS`]'s row, wrapping.
    Task(u8),
    /// A custom declarative scenario chat using its configured agent and task.
    Custom {
        agent: String,
        app: String,
        title: String,
    },
}

impl Story {
    pub(crate) fn agent(&self) -> &str {
        match self {
            Self::RateLimits => "Claude",
            Self::Billing => "Codex",
            Self::Task(index) => task(*index).agent,
            Self::Custom { agent, .. } => agent,
        }
    }

    /// The name the agent reports itself by.
    pub(crate) fn app(&self) -> &str {
        match self {
            Self::RateLimits => "claude",
            Self::Billing => "codex",
            Self::Task(index) => task(*index).app,
            Self::Custom { app, .. } => app,
        }
    }

    pub(crate) fn title(&self) -> &str {
        match self {
            Self::RateLimits => "Add rate limiting to the login endpoint",
            Self::Billing => "Migrate the billing tables",
            Self::Task(index) => task(*index).title,
            Self::Custom { title, .. } => title,
        }
    }

    /// The turns before the demo began, each a prompt and what followed.
    pub(crate) fn history(&self) -> Vec<(String, Vec<Step>)> {
        match self {
            Self::RateLimits => vec![(
                "Where do we check passwords on login?".to_owned(),
                vec![
                    Step::Tool {
                        kind: ToolKind::Search,
                        title: "Search \"verify_password\" in src/",
                        content: text(
                            "src/auth/login.rs:42: let ok = verify_password(&user.hash, &form.password)?;",
                        ),
                    },
                    Step::Say(
                        "Passwords are checked in `src/auth/login.rs`, in `login()`:\n\n```rust\nlet user = users::by_email(&db, &form.email).await?;\nlet ok = verify_password(&user.hash, &form.password)?;\nif !ok {\n    return Err(AuthError::BadCredentials);\n}\n```\n\nNothing limits how often it runs, so a client can try passwords as fast as it likes.",
                    ),
                ],
            )],
            Self::Billing => vec![(
                "How are amounts stored in the billing tables?".to_owned(),
                vec![
                    Step::Tool {
                        kind: ToolKind::Read,
                        title: "Read migrations/0031_invoices.sql",
                        content: text(
                            "CREATE TABLE invoice_lines (\n  id BIGSERIAL PRIMARY KEY,\n  amount NUMERIC(12, 4) NOT NULL\n);",
                        ),
                    },
                    Step::Say(
                        "Amounts are `NUMERIC(12, 4)` in dollars. Rounding happens in three places in the code: two round half up and the third rounds half to even.",
                    ),
                ],
            )],
            Self::Task(index) => task(*index)
                .history()
                .into_iter()
                .map(|(prompt, steps)| (prompt.to_owned(), steps))
                .collect(),
            Self::Custom { title, .. } => vec![(
                format!("Review context before starting: {title}"),
                vec![
                    Step::Tool {
                        kind: ToolKind::Search,
                        title: "Inspect repository files",
                        content: text("Located entry point and unit tests in src/."),
                    },
                    Step::Say(
                        "I reviewed the repository structure and existing tests; ready to implement the requested changes.",
                    ),
                ],
            )],
        }
    }

    /// The prompt and turn a working chat is in when the demo opens.
    pub(crate) fn opening(&self) -> (String, Vec<Step>) {
        match self {
            Self::RateLimits => (
                "Add rate limiting to the login endpoint: 5 tries a minute per IP and per account."
                    .to_owned(),
                rate_limits(),
            ),
            Self::Billing => (
                "Move billing amounts to integer cents and round half to even everywhere."
                    .to_owned(),
                billing(),
            ),
            Self::Task(index) => (task(*index).title.to_owned(), task(*index).opening()),
            Self::Custom { title, .. } => (
                title.clone(),
                vec![
                    Step::Think("Planning the minimal set of edits and regression tests."),
                    Step::Tool {
                        kind: ToolKind::Edit,
                        title: "Apply implementation changes",
                        content: vec![diff("src/lib.rs", Some("// TODO\n"), "// Implemented\n")],
                    },
                    Step::Say("Applied the changes and queued verification tests."),
                ],
            ),
        }
    }

    /// The turn a prompt gets: the agent looks, changes something, and
    /// says what it did. The words do not depend on the prompt.
    pub(crate) fn reply(&self, _prompt: &str) -> Vec<Step> {
        let path = match self {
            Self::RateLimits => "src/auth/limits.rs",
            Self::Billing => "src/billing/round.rs",
            Self::Task(_) | Self::Custom { .. } => "src/lib.rs",
        };
        vec![
            Step::Think("Let me look at what that touches before changing anything."),
            Step::Tool {
                kind: ToolKind::Search,
                title: "Search the codebase",
                content: text("4 files match"),
            },
            Step::Tool {
                kind: ToolKind::Edit,
                title: "Edit the code",
                content: vec![diff(
                    path,
                    Some("// TODO\n"),
                    "// Written by the demo: no file changed on disk.\n",
                )],
            },
            Step::Say(
                "Done. This is a demo, so nothing ran and no file changed; `sheprd demo journal` lists what this would have done.",
            ),
        ]
    }
}

fn rate_limits() -> Vec<Step> {
    vec![
        Step::Plan(vec![
            ("Find where login is handled", PlanStatus::Completed),
            (
                "Add a limiter keyed by IP and by account",
                PlanStatus::InProgress,
            ),
            ("Return 429 with Retry-After", PlanStatus::Pending),
            ("Cover it with tests", PlanStatus::Pending),
        ]),
        Step::Think(
            "Two keys: the client IP and the account email. A sliding window in the existing Redis keeps it working across the three API replicas, and the middleware stack already has a place for it before the handler.",
        ),
        Step::Spawn {
            call: "demo-callers",
            kind: ActivityKind::Subagent,
            label: "Find every caller of login()",
            detail: Some("Reading src/routes/mobile.rs"),
        },
        Step::Spawn {
            call: "demo-redis",
            kind: ActivityKind::Subagent,
            label: "Check the Redis key format",
            detail: Some("Searching for incr_window"),
        },
        Step::Tool {
            kind: ToolKind::Read,
            title: "Read src/auth/session.rs",
            content: text("pub struct Session { pub redis: RedisPool, ... }"),
        },
        Step::Tool {
            kind: ToolKind::Edit,
            title: "Edit src/auth/limits.rs",
            content: vec![diff(
                "src/auth/limits.rs",
                None,
                "use std::time::Duration;\n\n/// Five tries a minute, per IP and per account.\npub const LOGIN_LIMIT: Limit = Limit { tries: 5, window: Duration::from_secs(60) };\n\npub async fn check(redis: &RedisPool, keys: [&str; 2]) -> Result<(), Retry> {\n    for key in keys {\n        let count = redis.incr_window(key, LOGIN_LIMIT.window).await?;\n        if count > LOGIN_LIMIT.tries {\n            return Err(Retry::after(LOGIN_LIMIT.window));\n        }\n    }\n    Ok(())\n}\n",
            )],
        },
        Step::Tool {
            kind: ToolKind::Edit,
            title: "Edit src/auth/login.rs",
            content: vec![diff(
                "src/auth/login.rs",
                Some(
                    "pub async fn login(form: Form<Login>, db: Db) -> Result<Session> {\n    let user = users::by_email(&db, &form.email).await?;\n",
                ),
                "pub async fn login(form: Form<Login>, db: Db, ip: ClientIp) -> Result<Session> {\n    limits::check(&db.redis, [&ip.to_string(), &form.email]).await?;\n    let user = users::by_email(&db, &form.email).await?;\n",
            )],
        },
        Step::Plan(vec![
            ("Find where login is handled", PlanStatus::Completed),
            (
                "Add a limiter keyed by IP and by account",
                PlanStatus::Completed,
            ),
            ("Return 429 with Retry-After", PlanStatus::InProgress),
            ("Cover it with tests", PlanStatus::Pending),
        ]),
        Step::Spawn {
            call: "demo-watch",
            kind: ActivityKind::Shell,
            label: "cargo watch -x 'test auth'",
            detail: None,
        },
        Step::Show(Box::new(pull_request())),
        Step::Show(Box::new(tests_panel(false))),
        Step::Say(
            "The limiter is in, and `login()` checks it before it looks at the password:\n\n| Key | Limit | On the sixth try |\n| --- | --- | --- |\n| Client IP | 5 a minute | `429` with `Retry-After` |\n| Account email | 5 a minute | `429` with `Retry-After` |\n\nTwo sub-agents are checking the other callers and the Redis keys while the tests run.",
        ),
        Step::Finish {
            call: "demo-callers",
        },
        Step::Tool {
            kind: ToolKind::Execute,
            title: "cargo test auth",
            content: text("running 9 tests\n.........\ntest result: ok. 9 passed; 0 failed"),
        },
        Step::Finish { call: "demo-redis" },
        Step::Show(Box::new(tests_panel(true))),
        Step::Plan(vec![
            ("Find where login is handled", PlanStatus::Completed),
            (
                "Add a limiter keyed by IP and by account",
                PlanStatus::Completed,
            ),
            ("Return 429 with Retry-After", PlanStatus::Completed),
            ("Cover it with tests", PlanStatus::Completed),
        ]),
        Step::Say(
            "Login is now limited to **5 tries a minute** per IP and per account:\n\n- `src/auth/limits.rs` counts tries in a sliding window in Redis, so every replica shares it.\n- `login()` checks both keys first and answers `429 Too Many Requests` with `Retry-After`.\n- Three new tests cover allowing, blocking, and the window resetting.\n\nAll 9 auth tests pass.",
        ),
    ]
}

/// The branch's pull request, the same one the Pull requests board lists.
fn pull_request() -> Change {
    Change::PullRequest {
        pull_request: PullRequest {
            actions: vec![PullRequestAction::Created, PullRequestAction::Pushed],
            number: 142,
            repo: "acme/acme-api".to_owned(),
            url: PullRequest::url_of("acme/acme-api", 142),
        },
    }
}

/// The test suites as the agent reports them beside the chat, all of them
/// green once `done`.
fn tests_panel(done: bool) -> Change {
    let suite = |title: &str, passed: u64, total: u64| RailListItem {
        title: title.to_owned(),
        subtitle: None,
        dot: if passed == total {
            RailTone::Success
        } else {
            RailTone::Warning
        },
        value: Some(format!("{passed}/{total}")),
        spark: None,
        badge: None,
        action: None,
        mono: true,
    };
    let limits = if done { 3 } else { 1 };
    let passed = 6 + limits;
    let tone = if done {
        RailTone::Success
    } else {
        RailTone::Accent
    };
    Change::RailPanelUpsert {
        panel: Box::new(RailPanel {
            id: "tests".to_owned(),
            title: "Tests".to_owned(),
            icon: None,
            badge: Some(RailBadge {
                text: format!("{passed}/9"),
                tone,
            }),
            pinned: false,
            below_header: Some(RailProgress {
                id: None,
                label: None,
                value: Some(passed),
                max: 9,
                caption: None,
                tone,
                segments: Vec::new(),
                indeterminate: false,
            }),
            body: vec![RailComponent::List {
                id: None,
                items: vec![
                    suite("auth::login", 4, 4),
                    suite("auth::session", 2, 2),
                    suite("auth::limits", limits, 3),
                ],
            }],
        }),
    }
}

fn billing() -> Vec<Step> {
    vec![
        Step::Think(
            "Integer cents removes the three rounding paths at once. The migration converts existing rows in place, so it needs a transaction and a backup table first.",
        ),
        Step::Tool {
            kind: ToolKind::Edit,
            title: "Write migrations/0042_billing_cents.sql",
            content: vec![diff(
                "migrations/0042_billing_cents.sql",
                None,
                "BEGIN;\nCREATE TABLE invoice_lines_backup AS TABLE invoice_lines;\nALTER TABLE invoice_lines ADD COLUMN amount_cents BIGINT;\nUPDATE invoice_lines SET amount_cents = round(amount * 100);\nALTER TABLE invoice_lines DROP COLUMN amount;\nCOMMIT;\n",
            )],
        },
        Step::Ask {
            title: "psql -f migrations/0042_billing_cents.sql on the staging database",
        },
        Step::Tool {
            kind: ToolKind::Execute,
            title: "psql -f migrations/0042_billing_cents.sql",
            content: text("BEGIN\nSELECT 18342\nALTER TABLE\nUPDATE 18342\nALTER TABLE\nCOMMIT"),
        },
        Step::Say(
            "The staging database now stores **18,342** invoice lines in integer cents, with a backup table kept beside them. Next I'll switch the three rounding paths to one `round_half_even` helper.",
        ),
    ]
}

fn text(text: &str) -> Vec<ToolContent> {
    vec![ToolContent::Text {
        text: text.to_owned(),
    }]
}

fn diff(path: &str, old: Option<&str>, new: &str) -> ToolContent {
    ToolContent::Diff {
        new: new.to_owned(),
        old: old.map(str::to_owned),
        path: path.to_owned(),
    }
}

/// The generated chat `index` names, wrapping round the table.
fn task(index: u8) -> &'static Task {
    &TASKS[usize::from(index) % TASKS.len()]
}
