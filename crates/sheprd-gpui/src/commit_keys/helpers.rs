//! Keep the last approved batch independent of transient signing probes.
// i18n: migrated
use crate::{
    commit_keys::{CommitKeys, Helper, State},
    i18n::fl,
    notifications::safe_text,
    remote::links::install::update_helper,
};
use gpui::{App, BorrowAppContext};
use sheprd_client::ConnectTarget;

#[derive(Default)]
pub(super) enum Batch {
    #[default]
    Idle,
    Running {
        done: usize,
        total: usize,
    },
    Finished(Vec<Report>),
}

pub(super) struct Report {
    name: String,
    outcome: Outcome,
}

enum Outcome {
    Updated,
    Skipped,
    Failed(String),
}

impl Report {
    fn message(&self) -> String {
        let host = self.name.as_str();
        match &self.outcome {
            Outcome::Updated => fl!("settings-signing-helper-updated", host = host),
            Outcome::Skipped => fl!("settings-signing-helper-skipped", host = host),
            Outcome::Failed(error) => fl!(
                "settings-signing-helper-failed",
                host = host,
                error = error.as_str()
            ),
        }
    }
}

impl CommitKeys {
    fn helper_target(&self, id: &str) -> Option<(&str, &ConnectTarget)> {
        let (name, target) = self.hosts.as_ref()?.get(id)?;
        let target = target.as_ref()?;
        let link = self.links.get(id)?;
        if link.state != Some(State::Old) || link.running || link.due {
            return None;
        }
        Some((name, link.answered_by.as_ref().unwrap_or(target)))
    }

    pub(crate) fn outdated_helpers(cx: &App) -> Vec<Helper> {
        let Some(this) = cx.try_global::<Self>() else {
            return Vec::new();
        };
        this.hosts
            .iter()
            .flat_map(|hosts| hosts.keys())
            .filter_map(|id| {
                let (name, target) = this.helper_target(id)?;
                Some(Helper {
                    id: id.clone(),
                    name: name.to_owned(),
                    target: target.clone(),
                })
            })
            .collect()
    }

    pub(crate) fn helper_progress(cx: &App) -> Option<(usize, usize)> {
        match &cx.try_global::<Self>()?.helper_batch {
            Batch::Running { done, total } => Some((*done, *total)),
            _ => None,
        }
    }

    pub(crate) fn helper_report(cx: &App) -> Option<String> {
        let Batch::Finished(reports) = &cx.try_global::<Self>()?.helper_batch else {
            return None;
        };
        Some(
            reports
                .iter()
                .map(Report::message)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    pub(crate) fn dismiss_helper_report(cx: &mut App) {
        cx.update_global::<Self, _>(|this, _| {
            if matches!(this.helper_batch, Batch::Finished(_)) {
                this.helper_batch = Batch::Idle;
            }
        });
    }

    /// Run once across all windows. Revalidate the exact destination before
    /// each copy without rebuilding the fleet for every host.
    pub(crate) fn update_helpers(cx: &mut App, helpers: Vec<Helper>) {
        if helpers.is_empty()
            || Self::helper_progress(cx).is_some()
            || helpers != Self::outdated_helpers(cx)
        {
            return;
        }
        let total = helpers.len();
        cx.update_global::<Self, _>(|this, _| {
            this.helper_batch = Batch::Running { done: 0, total };
        });
        cx.spawn(async move |cx| {
            let mut reports = Vec::with_capacity(total);
            for helper in helpers {
                let current = cx.update(|cx| {
                    cx.global::<Self>().helper_target(&helper.id)
                        == Some((helper.name.as_str(), &helper.target))
                });
                let outcome = if current {
                    match cx
                        .background_executor()
                        .spawn(async move { update_helper(&helper.target) })
                        .await
                    {
                        Ok(()) => Outcome::Updated,
                        Err(error) => Outcome::Failed(safe_text(&error.to_string(), 180)),
                    }
                } else {
                    Outcome::Skipped
                };
                reports.push(Report {
                    name: safe_text(&helper.name, 48),
                    outcome,
                });
                cx.update(|cx| {
                    cx.update_global::<Self, _>(|this, _| {
                        this.helper_batch = Batch::Running {
                            done: reports.len(),
                            total,
                        };
                    })
                });
            }
            cx.update(|cx| {
                cx.update_global::<Self, _>(|this, _| this.helper_batch = Batch::Finished(reports));
                Self::check(cx);
            });
        })
        .detach();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::commit_keys::{
        CommitKeys,
        helpers::{Batch, Outcome, Report},
        tests::install,
    };
    use gpui::BorrowAppContext;

    #[gpui::test]
    #[allow(clippy::unwrap_used)]
    fn helper_report_survives_rechecks_until_dismissed(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let _carrier = install(cx, root.path());
        cx.update(|cx| {
            cx.update_global::<CommitKeys, _>(|keys, _| {
                keys.helper_batch = Batch::Finished(vec![
                    Report {
                        name: "studio".into(),
                        outcome: Outcome::Failed("first".into()),
                    },
                    Report {
                        name: "framework".into(),
                        outcome: Outcome::Failed("second".into()),
                    },
                    Report {
                        name: "moved".into(),
                        outcome: Outcome::Skipped,
                    },
                ]);
            });
            CommitKeys::check(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(CommitKeys::outdated_helpers(cx).is_empty());
            let report = CommitKeys::helper_report(cx).unwrap_or_default();
            for value in ["studio", "first", "framework", "second", "moved"] {
                assert!(report.contains(value));
            }
            CommitKeys::dismiss_helper_report(cx);
            assert!(CommitKeys::helper_report(cx).is_none());
        });
    }
}
