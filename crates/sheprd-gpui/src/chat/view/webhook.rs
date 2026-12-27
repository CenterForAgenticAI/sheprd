//! Where a chat a webhook started came from: a line above its first prompt
//! naming the trigger, what GitHub said happened, and the run, which it opens.

use crate::{
    SheprdWindow,
    automations::{Machine, Opened, ago, automate_pane, machine_of, unix_now},
    config::corners,
    i18n::fl,
    sidebar::ActivityPanel,
};
use gpui::{prelude::*, *};
use sheprd_automation::report::{RunHook, RunSummary};
use sheprd_chat_protocol::EntryKind;

/// What the delivery said happened: "CI failed on main", else the event.
pub(super) fn happened(hook: &RunHook) -> String {
    let checks = matches!(
        hook.event.as_str(),
        "workflow_run" | "check_suite" | "check_run"
    );
    let what = match hook.action.as_str() {
        "failure" | "timed_out" | "startup_failure" if checks => fl!("chat-webhook-ci-failed"),
        "success" if checks => fl!("chat-webhook-ci-passed"),
        "" => hook.event.clone(),
        action if hook.event.is_empty() => action.to_owned(),
        action => format!("{} {action}", hook.event),
    };
    match (what.is_empty(), hook.branch.is_empty()) {
        (true, _) => String::new(),
        (false, true) => what,
        (false, false) => fl!(
            "chat-webhook-on-branch",
            what = what,
            branch = hook.branch.as_str()
        ),
    }
}

/// The parts of the line after the trigger's name.
pub(super) fn facts(hook: &RunHook, run: &RunSummary, now: i64) -> Vec<String> {
    [happened(hook), hook.repo.clone(), ago(run.started_at, now)]
        .into_iter()
        .filter(|fact| !fact.is_empty())
        .collect()
}

impl SheprdWindow {
    /// The run a webhook started that opened the chat in `pane_id`.
    fn chat_webhook_run(&self, pane_id: &str) -> Option<(Machine, &RunSummary, &RunHook)> {
        let chat = self.chats.pane(pane_id)?;
        let machine = machine_of(&chat.target.route)?;
        let status = self.automations.host(&machine)?.status()?;
        let pane = automate_pane(&chat.target);
        let runs = status.runs.iter().chain(&status.webhook_chats);
        let (run, hook) = runs.into_iter().find_map(|run| {
            let hook = run.hook.as_deref()?;
            hook.panes.contains(&pane).then_some((run, hook))
        })?;
        Some((machine, run, hook))
    }

    /// The line, when row `index` is the chat's first prompt.
    pub(super) fn render_chat_webhook(
        &self,
        pane_id: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let entries = &self.chats.pane(pane_id)?.session.transcript().entries;
        let first = entries
            .iter()
            .position(|entry| matches!(entry.kind, EntryKind::User { .. }))?;
        if first != index {
            return None;
        }
        let (machine, run, hook) = self.chat_webhook_run(pane_id)?;
        let theme = &self.theme;
        let opened = Opened::Run {
            machine,
            path: run.script.clone(),
            run: run.id,
        };
        let name = run.trigger_name.clone().unwrap_or_else(|| run.name.clone());
        let hover = theme.active;
        let line = div()
            .id("chat-webhook")
            .debug_selector(|| "chat-webhook".into())
            .mb(px(8.))
            .px(px(12.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .rounded(px(corners::SMALL))
            .cursor_pointer()
            .hover(move |line| line.bg(rgb(hover)))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()))
            .child(
                svg()
                    .flex_none()
                    .path("icons/webhook.svg")
                    .size(px(12.))
                    .text_color(rgb(theme.subtext())),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.foreground))
                    .child(fl!("chat-webhook-name", trigger = name)),
            )
            .children(
                facts(hook, run, unix_now())
                    .into_iter()
                    .map(|fact| div().child(format!("· {fact}"))),
            )
            .child(
                div()
                    .text_color(rgb(theme.primary()))
                    .child(fl!("chat-webhook-run", run = run.id)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.show_activity_panel(ActivityPanel::Automations, window, cx);
                this.open_automation(opened.clone(), cx);
            }));
        Some(self.chat_column(line))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
