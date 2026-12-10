//! `agent { reuse = true }`: prompt the agent a script started in a space
//! before, while it is still open, instead of opening another tab there. A
//! reviewer that runs on every commit keeps its context and one tab this way.

use super::{
    LaunchAgent, OpenAgent, Outcome, StepContext, deliver_turns, discover_open_agents, note,
    record_existing_agent, snapshot_pane_tokens,
};
use crate::{steps::StepResult, store::AgentRow};
use sheprd_core_client::agent::Until;
use std::path::{Path, PathBuf};

/// Prompts the reusable agent for `step` and says what it did, or `None`
/// when there is none and a new one should start.
pub(super) fn prompt_reused(
    context: &StepContext<'_>,
    log: &Path,
    step: &LaunchAgent<'_>,
    until: Until<'_>,
) -> Option<Outcome> {
    let rows = context.store.agents(false).ok()?;
    let open = discover_open_agents(context.drive, until).ok()?;
    // A read-only step reuses only a chat started read-only; otherwise it
    // starts a new one with the restrictions.
    let rows = rows
        .into_iter()
        .filter(|row| {
            !step.read_only
                || super::read_only::started_read_only(
                    context.store,
                    context.script_path,
                    &row.pane,
                )
        })
        .collect::<Vec<_>>();
    let agent = pick(
        &rows,
        &open,
        context.script_path,
        step.harness,
        step.space,
        step.cwd,
    )?
    .clone();
    Some(prompt(context, log, step, &agent, until))
}

fn prompt(
    context: &StepContext<'_>,
    log: &Path,
    step: &LaunchAgent<'_>,
    agent: &OpenAgent,
    until: Until<'_>,
) -> Outcome {
    // The runner reserved this step's agent slot before it called the step;
    // `record_existing_agent` takes it, as a new agent's record does.
    let cwd = agent
        .cwd
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .or_else(|| step.cwd.map(str::to_owned))
        .unwrap_or_default();
    let prompt_at = (context.now)();
    let baseline = snapshot_pane_tokens(context.drive, step.harness, &agent.pane, &cwd, prompt_at);
    // A busy chat queues the prompt and takes it up after its current turn.
    deliver_turns(
        context.drive,
        &agent.pane,
        agent.chat_endpoint.as_ref(),
        step.prompt,
        step.follow_ups,
        step.wait,
        until,
    )?;
    record_existing_agent(
        context,
        step.position,
        step.harness,
        &agent.pane,
        &cwd,
        prompt_at,
        baseline,
    )?;
    let line = format!(
        "prompted the {} agent it started before in pane {} at {cwd}",
        step.harness, agent.pane
    );
    note(log, &line);
    Ok(StepResult {
        ok: true,
        log_tail: line,
        worktree: Some(cwd),
        pane: Some(agent.pane.clone()),
        run_id: Some(agent.pane.clone()),
        ..StepResult::default()
    })
}

/// The open agent of `harness` that script `script` started most recently in
/// `space` (by id) or `cwd` (by checkout).
pub(super) fn pick<'a>(
    rows: &[AgentRow],
    open: &'a [OpenAgent],
    script: &str,
    harness: &str,
    space: Option<&str>,
    cwd: Option<&str>,
) -> Option<&'a OpenAgent> {
    let target = cwd.filter(|cwd| !cwd.is_empty()).map(canonical);
    let mut mine = rows
        .iter()
        .filter(|row| row.path == script && row.harness == harness)
        .collect::<Vec<_>>();
    mine.sort_by_key(|row| std::cmp::Reverse(row.started_at));
    mine.into_iter().find_map(|row| {
        let agent = open.iter().find(|agent| agent.pane == row.pane)?;
        let same_space = space.is_some_and(|space| agent.space_id.as_deref() == Some(space));
        let same_dir = target.as_ref().is_some_and(|target| {
            let dir = agent.cwd.clone().unwrap_or_else(|| PathBuf::from(&row.cwd));
            canonical(&dir.to_string_lossy()) == *target
        });
        (same_space || same_dir).then_some(agent)
    })
}

fn canonical(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn row(pane: &str, harness: &str, cwd: &str, started_at: i64) -> AgentRow {
        AgentRow {
            path: "/s/review.luau".to_owned(),
            harness: harness.to_owned(),
            pane: pane.to_owned(),
            cwd: cwd.to_owned(),
            started_at,
            ..AgentRow::default()
        }
    }

    fn open(pane: &str, space: Option<&str>, cwd: &str) -> OpenAgent {
        OpenAgent {
            pane: pane.to_owned(),
            space_id: space.map(str::to_owned),
            cwd: Some(PathBuf::from(cwd)),
            branch: None,
            agent: None,
            idle: true,
            chat_endpoint: None,
            pull_requests: Vec::new(),
        }
    }

    #[test]
    fn picks_the_newest_open_agent_of_the_script_in_that_checkout() {
        let rows = [
            row("p1", "codex", "/nowhere/a", 10),
            row("p2", "codex", "/nowhere/a", 20),
            row("p3", "codex", "/nowhere/b", 30),
            row("p4", "claude", "/nowhere/a", 40),
        ];
        let agents = [
            open("p1", None, "/nowhere/a"),
            open("p2", None, "/nowhere/a"),
            open("p3", None, "/nowhere/b"),
            open("p4", None, "/nowhere/a"),
        ];
        let found = pick(
            &rows,
            &agents,
            "/s/review.luau",
            "codex",
            None,
            Some("/nowhere/a"),
        );
        assert_eq!(found.map(|agent| agent.pane.as_str()), Some("p2"));
    }

    #[test]
    fn a_closed_agent_or_another_script_is_not_reused() {
        let rows = [row("p1", "codex", "/nowhere/a", 10)];
        assert!(
            pick(
                &rows,
                &[],
                "/s/review.luau",
                "codex",
                None,
                Some("/nowhere/a")
            )
            .is_none()
        );
        let agents = [open("p1", None, "/nowhere/a")];
        assert!(
            pick(
                &rows,
                &agents,
                "/s/other.luau",
                "codex",
                None,
                Some("/nowhere/a")
            )
            .is_none()
        );
        assert!(
            pick(
                &rows,
                &agents,
                "/s/review.luau",
                "codex",
                None,
                Some("/nowhere/b")
            )
            .is_none()
        );
    }

    #[test]
    fn a_herdr_space_matches_by_id() {
        let rows = [row("p1", "codex", "", 10)];
        let agents = [open("p1", Some("w7"), "/nowhere/a")];
        let found = pick(&rows, &agents, "/s/review.luau", "codex", Some("w7"), None);
        assert_eq!(found.map(|agent| agent.pane.as_str()), Some("p1"));
    }
}
