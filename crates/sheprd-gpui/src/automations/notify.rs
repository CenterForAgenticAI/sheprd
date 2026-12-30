//! Telling the user, once, that a host wants them: a script newly waiting
//! for approval, or a run that newly failed, halted, or stopped. The first
//! read of a host only learns what is already there, so opening the app
//! does not replay every old failure.

use super::model;
use crate::{SheprdWindow, i18n::fl};
use gpui::Context;
use sheprd_automation::report::{ScriptState, Status};
use std::collections::HashSet;

/// What a host's notifications already covered.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    initialized: bool,
    /// Scripts waiting for approval, by file and content.
    approvals: HashSet<(String, String)>,
    /// Runs that ended badly, by ID.
    failures: HashSet<i64>,
}

/// One notification to post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) host: String,
    pub(crate) is_error: bool,
}

impl Seen {
    /// Learns `status`; what is new since the last read.
    pub(crate) fn observe(&mut self, host: &str, status: &Status) -> Vec<Notice> {
        let approvals: HashSet<(String, String)> = status
            .scripts
            .iter()
            .filter(|script| script.state == ScriptState::AwaitingApproval)
            .map(|script| (script.path.clone(), script.hash.clone()))
            .collect();
        let failed = status
            .runs
            .iter()
            .chain(
                status
                    .scripts
                    .iter()
                    .filter_map(|script| script.last_run.as_ref()),
            )
            .filter(|run| model::failed(run.state));
        let mut notices = Vec::new();
        let mut failures = HashSet::new();
        for run in failed {
            if !failures.insert(run.id) || !self.initialized || self.failures.contains(&run.id) {
                continue;
            }
            notices.push(Notice {
                title: fl!(
                    "automations-notify-failed",
                    name = run.name.as_str(),
                    host = host
                ),
                body: run
                    .detail
                    .clone()
                    .unwrap_or_else(|| fl!("automations-notify-unfinished")),
                host: host.to_owned(),
                is_error: true,
            });
        }
        if self.initialized {
            for script in &status.scripts {
                let key = (script.path.clone(), script.hash.clone());
                if approvals.contains(&key) && !self.approvals.contains(&key) {
                    notices.push(Notice {
                        title: fl!(
                            "automations-notify-approval",
                            name = script.name.as_str(),
                            host = host
                        ),
                        body: fl!("automations-notify-approval-body"),
                        host: host.to_owned(),
                        is_error: false,
                    });
                }
            }
        }
        // Failures stay remembered while the host lists them, so one that
        // falls out of the recent runs and back is not news.
        self.failures.extend(failures);
        self.approvals = approvals;
        self.initialized = true;
        notices
    }
}

impl SheprdWindow {
    /// Posts each notice through the unified desktop alert pipeline (OS
    /// notification when `System`, redesigned in-app card when `Sheprd`, and
    /// Notification History in all modes unless `Off`).
    pub(super) fn post_automation_notices(&mut self, notices: Vec<Notice>, cx: &mut Context<Self>) {
        use crate::{
            config::NotificationDelivery,
            notifications::{
                desktop::{DesktopAlert, DesktopAlertKind, DesktopAlertTarget, DesktopAlerts},
                safe_text,
            },
            window::{main_window::MainWindow, system_notifications},
        };
        let delivery = self.config.notifications.delivery();
        if delivery == NotificationDelivery::Off {
            return;
        }
        let now = std::time::Instant::now();
        let fallback_host = fl!("notifications-host-local");
        for notice in notices {
            let kind = if notice.is_error {
                DesktopAlertKind::Error
            } else {
                DesktopAlertKind::Automation
            };
            let id = cx.default_global::<DesktopAlerts>().alloc_id();
            let alert = DesktopAlert {
                id,
                tag: format!("auto:{}:{}", notice.host, notice.title),
                kind,
                host_label: (!notice.host.is_empty()).then(|| safe_text(&notice.host, 48)),
                category_pill: Some(if notice.is_error {
                    fl!("notifications-category-error")
                } else {
                    fl!("notifications-category-automation")
                }),
                agent: None,
                title: safe_text(&notice.title, 140),
                digest_line: None,
                body: (!notice.body.is_empty()).then(|| safe_text(&notice.body, 280)),
                wizz: false,
                target: DesktopAlertTarget::Automation { host: notice.host },
                request: None,
                permission_key: None,
                pr_url: None,
                next_step: None,
                at: std::time::SystemTime::now(),
                expires_at: now + kind.lifetime(),
                paused_remaining: None,
            };
            cx.default_global::<DesktopAlerts>()
                .record_history(&alert, &fallback_host);
            if self.config.notifications.quiet() {
                continue;
            }
            match delivery {
                NotificationDelivery::Off => {}
                NotificationDelivery::App => {
                    cx.default_global::<DesktopAlerts>().push_active(alert, now);
                }
                NotificationDelivery::System => {
                    if let Some(handle) = MainWindow::all(cx).into_iter().next() {
                        system_notifications::post_desktop_alert(handle, alert, cx);
                    }
                }
            }
        }
        cx.notify();
    }
}
