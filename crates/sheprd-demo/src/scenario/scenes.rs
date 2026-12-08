//! Each demo host's opening scene: what its agents are doing, and the
//! output its shells show.

use super::Builder;
use crate::{
    chat::Story,
    script::{Agent, Ending},
};
use sheprd_session::panes::Axis;

type Result = std::result::Result<(), crate::Error>;

/// The first look: one computer, two projects, and an agent of each way of
/// running one: Claude in a chat (ACP), OpenCode in its own terminal (CLI).
pub(super) fn starter(b: &mut Builder<'_>) -> Result {
    let (api, cwd) = b.workspace("acme-api")?;
    let claude = b.chat(&cwd, "claude", Story::RateLimits, true)?;
    let tests = b.shell(&cwd, "cargo test", &TEST_RUN)?;
    b.tab(&api, "Rate limits", claude, Some((Axis::Row, tests)))?;
    let (web, cwd) = b.workspace("acme-web")?;
    let opencode = b.agent(
        &cwd,
        "opencode",
        Agent::new(
            "opencode",
            "OpenCode",
            "sonnet",
            "Fix the checkout button on mobile",
            &[
                "Read app/checkout/Button.tsx",
                "Edit app/checkout/Button.tsx (+9 −4)",
                "Run pnpm test checkout",
            ],
            Ending::Permission,
        )
        .at(1, 8),
    )?;
    b.tab(&web, "Checkout", opencode, None)
}

/// The demo's own computer: agents of four kinds across a web product.
pub(super) fn studio(b: &mut Builder<'_>) -> Result {
    let (api, cwd) = b.workspace("acme-api")?;
    let claude = b.chat(&cwd, "claude", Story::RateLimits, true)?;
    let tests = b.shell(&cwd, "cargo test", &TEST_RUN)?;
    let codex = b.chat(&cwd, "codex", Story::Billing, true)?;
    b.tab(&api, "Rate limits", claude, Some((Axis::Row, tests)))?;
    b.tab(&api, "Billing", codex, None)?;

    let (web, cwd) = b.workspace("acme-web")?;
    let opencode = b.agent(
        &cwd,
        "opencode",
        Agent::new(
            "opencode",
            "OpenCode",
            "sonnet",
            "Fix the checkout button on mobile",
            &[
                "Read app/checkout/Button.tsx",
                "Edit app/checkout/Button.tsx (+9 −4)",
                "Run pnpm test checkout",
            ],
            Ending::Done,
        )
        .ended(),
    )?;
    let cursor = b.agent(
        &cwd,
        "cursor-agent",
        Agent::new(
            "cursor",
            "Cursor",
            "composer",
            "Translate the settings page",
            &[
                "Read locales/en.json",
                "Write locales/fr.json",
                "Write locales/de.json",
                "Run pnpm lint",
            ],
            Ending::Idle,
        )
        .at(0, 10),
    )?;
    b.tab(&web, "Checkout", opencode, None)?;
    b.tab(&web, "i18n", cursor, None)?;

    let (infra, cwd) = b.workspace("infra")?;
    let pi = b.agent(
        &cwd,
        "pi",
        Agent::new(
            "pi",
            "Pi",
            "kimi-k2",
            "Rotate the staging certificates",
            &["Read terraform/staging/tls.tf", "Run terraform plan"],
            Ending::Permission,
        )
        .ended(),
    )?;
    let logs = b.shell(&cwd, "kubectl logs -f deploy/api", &LOG_TAIL)?;
    b.tab(&infra, "Certificates", pi, Some((Axis::Column, logs)))
}

/// A Linux build machine: long jobs, a failing test, and an agent waiting
/// on a question.
pub(super) fn build_box(b: &mut Builder<'_>) -> Result {
    let (ml, cwd) = b.workspace("ml-pipeline")?;
    let codex = b.agent(
        &cwd,
        "codex",
        Agent::new(
            "codex",
            "Codex",
            "gpt-5.5",
            "Speed up the feature extraction step",
            &[
                "Read pipeline/features.py",
                "Profile pipeline/features.py",
                "Edit pipeline/features.py (+31 −18)",
                "Run pytest tests/test_features.py",
                "Edit pipeline/features.py (+3 −1)",
                "Run pytest tests/test_features.py",
            ],
            Ending::Done,
        )
        .at(1, 9),
    )?;
    let train = b.shell(&cwd, "python train.py --epochs 40", &TRAINING)?;
    b.tab(&ml, "Features", codex, Some((Axis::Row, train)))?;
    let copilot = b.agent(
        &cwd,
        "copilot",
        Agent::new(
            "copilot",
            "Copilot",
            "gpt-5.5",
            "Fix the flaky dataloader test",
            &[
                "Read tests/test_loader.py",
                "Run pytest tests/test_loader.py -x",
            ],
            Ending::Permission,
        )
        .ended(),
    )?;
    let pytest = b.shell(&cwd, "pytest -x", &PYTEST_FAIL)?;
    b.tab(&ml, "Flaky test", copilot, Some((Axis::Column, pytest)))?;

    let (etl, cwd) = b.workspace("data-etl")?;
    let claude = b.agent(
        &cwd,
        "claude",
        Agent::new(
            "claude",
            "Claude Code",
            "sonnet",
            "Backfill last week's events",
            &[
                "Read jobs/backfill.sql",
                "Run dbt run --select backfill",
                "Read logs/dbt.log",
                "Edit jobs/backfill.sql (+5 −2)",
                "Run dbt run --select backfill",
            ],
            Ending::Idle,
        )
        .at(3, 12),
    )?;
    b.tab(&etl, "Backfill", claude, None)
}

/// A cloud sandbox: two agents on the public sites.
pub(super) fn sprite(b: &mut Builder<'_>) -> Result {
    let (landing, cwd) = b.workspace("landing-page")?;
    let grok = b.agent(
        &cwd,
        "grok",
        Agent::new(
            "grok",
            "Grok",
            "grok-5",
            "Redesign the pricing section",
            &[
                "Read src/sections/Pricing.astro",
                "Edit src/sections/Pricing.astro (+64 −40)",
                "Run pnpm build",
                "Open the preview",
            ],
            Ending::Done,
        )
        .at(1, 7),
    )?;
    b.tab(&landing, "Pricing", grok, None)?;

    let (docs, cwd) = b.workspace("docs-site")?;
    let qwen = b.agent(
        &cwd,
        "qwen",
        Agent::new(
            "qwen",
            "Qwen Code",
            "qwen3-coder",
            "Document the webhooks API",
            &[
                "Read api/webhooks.ts",
                "Write docs/webhooks.md",
                "Run pnpm docs:check",
            ],
            Ending::Done,
        )
        .ended(),
    )?;
    let serve = b.shell(&cwd, "pnpm docs:dev", &DOCS_SERVER)?;
    b.tab(&docs, "Webhooks", qwen, Some((Axis::Row, serve)))
}

pub(super) const TEST_RUN: [&str; 14] = [
    "   Compiling acme-api v0.4.2",
    "    Finished `test` profile in 3.84s",
    "     Running unittests src/lib.rs",
    "running 9 tests",
    "test auth::limits::allows_under_limit ... ok",
    "test auth::limits::blocks_over_limit ... ok",
    "test auth::limits::resets_after_window ... ok",
    "test auth::login::rejects_bad_password ... ok",
    "test auth::login::accepts_good_password ... ok",
    "test auth::session::expires ... ok",
    "test auth::session::refreshes ... ok",
    "test billing::cents::rounds_half_even ... ok",
    "test billing::cents::sums_lines ... ok",
    "test result: ok. 9 passed; 0 failed; finished in 0.21s",
];

pub(super) const LOG_TAIL: [&str; 10] = [
    "12:04:01 INFO  api  GET /health 200 1ms",
    "12:04:02 INFO  api  POST /login 200 38ms",
    "12:04:02 INFO  api  GET /v1/invoices 200 12ms",
    "12:04:03 WARN  api  slow query billing.lines 412ms",
    "12:04:04 INFO  api  POST /login 429 2ms (rate limited)",
    "12:04:05 INFO  api  GET /v1/customers 200 9ms",
    "12:04:06 error api  upstream tls: certificate expires in 6 days",
    "12:04:07 INFO  api  GET /health 200 1ms",
    "12:04:08 INFO  api  POST /v1/checkout 201 54ms",
    "12:04:09 INFO  api  GET /v1/invoices 200 11ms",
];

pub(super) const TRAINING: [&str; 10] = [
    "epoch  1/40  loss 2.314  acc 0.112  lr 3.0e-4  41s",
    "epoch  2/40  loss 1.902  acc 0.287  lr 3.0e-4  40s",
    "epoch  3/40  loss 1.511  acc 0.441  lr 3.0e-4  40s",
    "epoch  4/40  loss 1.208  acc 0.563  lr 3.0e-4  41s",
    "epoch  5/40  loss 0.997  acc 0.648  lr 2.8e-4  40s",
    "  checkpoint saved: runs/0042/epoch-05.pt",
    "epoch  6/40  loss 0.861  acc 0.702  lr 2.8e-4  40s",
    "epoch  7/40  loss 0.774  acc 0.738  lr 2.8e-4  41s",
    "epoch  8/40  loss 0.712  acc 0.761  lr 2.6e-4  40s",
    "epoch  9/40  loss 0.668  acc 0.779  lr 2.6e-4  40s",
];

pub(super) const PYTEST_FAIL: [&str; 9] = [
    "============ test session starts ============",
    "collected 42 items",
    "tests/test_loader.py ........F",
    "================== FAILURES ==================",
    "____ test_shuffle_is_deterministic ____",
    "    assert first_batch == second_batch",
    "E   AssertionError: batches differ at index 3",
    "tests/test_loader.py:88: AssertionError",
    "========= 1 FAILED, 8 passed in 2.31s =========",
];

pub(super) const DOCS_SERVER: [&str; 6] = [
    "> docs@1.8.0 docs:dev",
    "  VitePress dev server running at:",
    "  ➜  Local:   http://localhost:5173/",
    "  page reload docs/webhooks.md",
    "  page reload docs/webhooks.md",
    "  hmr update /docs/webhooks.md",
];
