//! The made-up world a demo opens on: projects, their workspaces and tabs,
//! and the agents and shells at work in them. Every name is invented.

use crate::{
    script::{Agent, Ending, Shell},
    world::{Program, Term, World},
};
use sheprd_backend::TerminalId;
use sheprd_session::{
    panes::{Axis, Panes},
    spaces::{DOC, Edit, Spaces, Tab, Workspace},
};
use std::{collections::BTreeMap, path::Path};

/// The projects the demo shows, as folders under the profile's `projects`.
pub const PROJECTS: [&str; 3] = ["acme-api", "acme-web", "infra"];

/// Fills `world` with the opening scene, its projects under `projects`.
pub(crate) fn populate(world: &mut World, projects: &Path) -> Result<(), crate::Error> {
    let dir = |name: &str| projects.join(name).to_string_lossy().into_owned();
    let (api, web, infra) = (dir(PROJECTS[0]), dir(PROJECTS[1]), dir(PROJECTS[2]));
    let mut spaces = Spaces::default();
    let mut tabs = 0;

    let claude = world.address();
    world.add(Term::new(
        &claude,
        &api,
        &["claude"],
        Program::Agent(
            Agent::new(
                "claude",
                "Claude Code",
                "opus",
                "Add rate limiting to the login endpoint",
                &[
                    "Read src/auth/login.rs",
                    "Read src/auth/session.rs",
                    "Search for existing middleware",
                    "Edit src/auth/limits.rs (+42 −3)",
                    "Edit src/auth/login.rs (+6 −1)",
                    "Run cargo test auth",
                    "Edit src/auth/limits.rs (+4 −2)",
                    "Run cargo test auth",
                ],
                Ending::Done,
            )
            .at(2, 3),
        ),
    ));
    let tests = world.address();
    world.add(Term::new(
        &tests,
        &api,
        &["zsh"],
        Program::Shell(Shell::new("cargo test", &TEST_RUN)),
    ));
    let codex = world.address();
    world.add(Term::new(
        &codex,
        &api,
        &["codex"],
        Program::Agent(
            Agent::new(
                "codex",
                "Codex",
                "gpt-5.5",
                "Migrate the billing tables",
                &[
                    "Read migrations/",
                    "Write migrations/0042_billing_cents.sql",
                    "Run psql -f migrations/0042_billing_cents.sql",
                ],
                Ending::Permission,
            )
            .at(2, 4),
        ),
    ));
    keep(&mut spaces, "space-1", PROJECTS[0], &api)?;
    let mut panes = Panes::single(id(&claude)?);
    panes
        .split(&id(&claude)?, Axis::Row, id(&tests)?)
        .map_err(|_| crate::Error::Scenario)?;
    open(&mut spaces, &mut tabs, "space-1", "Rate limits", panes)?;
    open(
        &mut spaces,
        &mut tabs,
        "space-1",
        "Billing",
        Panes::single(id(&codex)?),
    )?;

    let opencode = world.address();
    world.add(Term::new(
        &opencode,
        &web,
        &["opencode"],
        Program::Agent(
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
        ),
    ));
    let cursor = world.address();
    world.add(Term::new(
        &cursor,
        &web,
        &["cursor-agent"],
        Program::Agent(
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
            .at(0, 5),
        ),
    ));
    keep(&mut spaces, "space-2", PROJECTS[1], &web)?;
    open(
        &mut spaces,
        &mut tabs,
        "space-2",
        "Checkout",
        Panes::single(id(&opencode)?),
    )?;
    open(
        &mut spaces,
        &mut tabs,
        "space-2",
        "i18n",
        Panes::single(id(&cursor)?),
    )?;

    let pi = world.address();
    world.add(Term::new(
        &pi,
        &infra,
        &["pi"],
        Program::Agent(
            Agent::new(
                "pi",
                "Pi",
                "kimi-k2",
                "Rotate the staging certificates",
                &["Read terraform/staging/tls.tf", "Run terraform plan"],
                Ending::Permission,
            )
            .ended(),
        ),
    ));
    let logs = world.address();
    world.add(Term::new(
        &logs,
        &infra,
        &["zsh"],
        Program::Shell(Shell::new("kubectl logs -f deploy/api", &LOG_TAIL)),
    ));
    keep(&mut spaces, "space-3", PROJECTS[2], &infra)?;
    let mut panes = Panes::single(id(&pi)?);
    panes
        .split(&id(&pi)?, Axis::Column, id(&logs)?)
        .map_err(|_| crate::Error::Scenario)?;
    open(&mut spaces, &mut tabs, "space-3", "Certificates", panes)?;

    world.set_doc(DOC, spaces.to_value()?);
    Ok(())
}

/// What a terminal the person starts pretends to run: the agent its
/// command names, else a shell.
pub(crate) fn program_for(argv: &[&str]) -> Program {
    let program = argv.first().copied().unwrap_or_default();
    let base = program.rsplit('/').next().unwrap_or(program);
    let agent = |app, title, model| {
        Program::Agent(Agent::new(
            app,
            title,
            model,
            "Getting started",
            &[
                "Read README.md",
                "Search the codebase",
                "Summarize the project",
            ],
            Ending::Idle,
        ))
    };
    match base {
        "claude" => agent("claude", "Claude Code", "opus"),
        "codex" => agent("codex", "Codex", "gpt-5.5"),
        "opencode" => agent("opencode", "OpenCode", "sonnet"),
        "pi" => agent("pi", "Pi", "kimi-k2"),
        "copilot" => agent("copilot", "Copilot", "gpt-5.5"),
        "cursor-agent" | "cursor" => agent("cursor", "Cursor", "composer"),
        _ => Program::Shell(Shell::new("", &[])),
    }
}

fn id(address: &str) -> Result<TerminalId, crate::Error> {
    TerminalId::new(address).map_err(|_| crate::Error::Scenario)
}

fn keep(spaces: &mut Spaces, id: &str, label: &str, cwd: &str) -> Result<(), crate::Error> {
    spaces.apply(Edit::KeepWorkspace(Workspace {
        id: id.to_owned(),
        label: label.to_owned(),
        custom: false,
        cwd: cwd.to_owned(),
    }))?;
    Ok(())
}

fn open(
    spaces: &mut Spaces,
    tabs: &mut u32,
    workspace: &str,
    name: &str,
    panes: Panes,
) -> Result<(), crate::Error> {
    *tabs += 1;
    spaces.apply(Edit::OpenTab(Tab {
        id: format!("tab-{tabs}"),
        workspace_id: workspace.to_owned(),
        title: name.to_owned(),
        name: Some(name.to_owned()),
        names: BTreeMap::new(),
        panes,
        zoomed: None,
    }))?;
    Ok(())
}

const TEST_RUN: [&str; 14] = [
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

const LOG_TAIL: [&str; 10] = [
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
