//! Automatic live progress bar published to the worktree's ACP chat right
//! sidebar while an automation pass runs, and cleaned up as soon as the pass
//! ends (or when the script publishes its own explicit `rail_panel`).

use crate::paths::Paths;
use sheprd_chat_protocol::{
    RailBadge, RailCheckItem, RailComponent, RailPanel, RailProgress, RailSource, RailTone,
    WorktreeRailPanel,
    rail::{MAX_LABEL_BYTES, MAX_PANEL_ITEMS},
    worktree_rail::{prune_runs_in, remove_in, resolve_worktree_root, upsert_in},
};
use std::path::{Path, PathBuf};

/// Prefix of transient automatic progress panels managed by the runner.
pub(crate) const AUTO_PROGRESS_PREFIX: &str = "automation-run-";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StepStatus {
    Running,
    Succeeded,
    Failed,
}

struct RecordedStep {
    position: u32,
    label: String,
    status: StepStatus,
}

/// RAII-guarded progress publisher for one pass of an automation run.
pub(crate) struct PassProgress {
    base: Option<PathBuf>,
    run_id: i64,
    panel_id: String,
    title: String,
    owner: String,
    targets: Vec<PathBuf>,
    steps: Vec<RecordedStep>,
    suppressed: bool,
    now: fn() -> i64,
}

impl PassProgress {
    pub(crate) fn new(
        base: Option<PathBuf>,
        run_id: i64,
        title: String,
        owner: String,
        initial_worktree: Option<&Path>,
        now: fn() -> i64,
    ) -> Self {
        let mut targets = Vec::new();
        if let Some(dir) = initial_worktree {
            targets.push(resolve_worktree_root(dir));
        }
        Self {
            base,
            run_id,
            panel_id: format!("{AUTO_PROGRESS_PREFIX}{run_id}"),
            title: clean_label(&title, "Automation"),
            owner: clean_label(&owner, "automation"),
            targets,
            steps: Vec::new(),
            suppressed: false,
            now,
        }
    }

    /// Suppresses the automatic progress panel (e.g. when the script calls
    /// `rail_panel` itself) and immediately removes any transient panel already
    /// written so the user never sees duplicate progress panels.
    pub(crate) fn suppress(&mut self) {
        if !self.suppressed {
            self.suppressed = true;
            self.clear();
        }
    }

    /// Publishes an updated progress bar before step `position` starts.
    pub(crate) fn begin_step(
        &mut self,
        position: u32,
        summary: &str,
        completed: usize,
        total: usize,
        worktree_cwd: Option<&Path>,
    ) {
        if let Some(dir) = worktree_cwd {
            self.add_target(dir);
        }
        let label = clean_label(summary, "Running step");
        if self.steps.len() >= MAX_PANEL_ITEMS {
            self.steps.remove(0);
        }
        self.steps.push(RecordedStep {
            position,
            label: label.clone(),
            status: StepStatus::Running,
        });
        if self.suppressed {
            return;
        }
        self.publish(&label, completed, total.max(completed + 1));
    }

    /// Marks step `position` finished and records any newly discovered worktree
    /// (for example from a `worktree` or `agent` step).
    pub(crate) fn finish_step(
        &mut self,
        position: u32,
        ok: bool,
        discovered_worktree: Option<&Path>,
    ) {
        if let Some(dir) = discovered_worktree {
            self.add_target(dir);
        }
        if let Some(step) = self.steps.iter_mut().rev().find(|s| s.position == position) {
            step.status = if ok {
                StepStatus::Succeeded
            } else {
                StepStatus::Failed
            };
        }
    }

    fn add_target(&mut self, dir: &Path) {
        let root = resolve_worktree_root(dir);
        if !self.targets.contains(&root) {
            self.targets.push(root);
        }
    }

    fn publish(&self, active_label: &str, completed: usize, total: usize) {
        let Some(base) = &self.base else {
            return;
        };
        if self.targets.is_empty() {
            return;
        }
        let step_num = (completed + 1).min(total);
        let items: Vec<RailCheckItem> = self
            .steps
            .iter()
            .map(|step| RailCheckItem {
                id: format!("step-{}", step.position),
                label: step.label.clone(),
                detail: None,
                checked: step.status == StepStatus::Succeeded,
                interactive: false,
                badge: match step.status {
                    StepStatus::Running => Some(RailBadge {
                        text: "running".to_owned(),
                        tone: RailTone::Accent,
                    }),
                    StepStatus::Succeeded => None,
                    StepStatus::Failed => Some(RailBadge {
                        text: "failed".to_owned(),
                        tone: RailTone::Danger,
                    }),
                },
            })
            .collect();
        let entry = WorktreeRailPanel {
            panel: RailPanel {
                id: self.panel_id.clone(),
                title: self.title.clone(),
                icon: None,
                badge: Some(RailBadge {
                    text: format!("{step_num}/{total}"),
                    tone: RailTone::Accent,
                }),
                pinned: true,
                below_header: Some(RailProgress {
                    id: Some("run-progress".to_owned()),
                    label: Some(active_label.to_owned()),
                    value: Some(completed as u64),
                    max: total.max(1) as u64,
                    caption: Some(format!("Step {step_num} of {total}")),
                    tone: RailTone::Accent,
                    segments: Vec::new(),
                    indeterminate: false,
                }),
                body: vec![RailComponent::Checklist {
                    id: Some("steps".to_owned()),
                    items,
                }],
            },
            source: RailSource::Automation,
            owner: Some(self.owner.clone()),
            run_id: Some(self.run_id),
            updated_at: Some((self.now)()),
        };
        for target in &self.targets {
            let _ = upsert_in(base, target, &entry);
        }
    }

    fn clear(&self) {
        let Some(base) = &self.base else {
            return;
        };
        for target in &self.targets {
            let _ = remove_in(base, target, &self.panel_id);
        }
    }
}

impl Drop for PassProgress {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Removes orphaned automatic progress panels left behind by runs that were
/// interrupted when a previous daemon exited unexpectedly.
pub(crate) fn cleanup_interrupted(paths: &Paths, interrupted_run_ids: &[i64]) {
    if let Some(base) = &paths.worktree_rail {
        prune_runs_in(base, interrupted_run_ids, AUTO_PROGRESS_PREFIX);
    }
}

/// Strips control characters and trims to `MAX_LABEL_BYTES` on a valid UTF-8
/// boundary so progress panel text always passes `RailPanel::validate`.
pub(crate) fn clean_label(text: &str, fallback: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return fallback.to_owned();
    }
    if collapsed.len() <= MAX_LABEL_BYTES {
        return collapsed;
    }
    let mut end = MAX_LABEL_BYTES;
    while end > 0 && !collapsed.is_char_boundary(end) {
        end -= 1;
    }
    let truncated = collapsed[..end].trim_end();
    if truncated.is_empty() {
        fallback.to_owned()
    } else {
        truncated.to_owned()
    }
}
