//! A window's side of requests from agents in Herdr 2 terminals on another
//! host (see `core_terminals::requests`): serve each new one once, in the
//! workspace of the tab that shows its terminal, then remove its labels.
//! Caller identity comes from the terminal carrying the labels, never from
//! a pane identifier supplied by the requesting process.

use super::{PART, PREFIX, Request, Seen, SeenKey, presence};
use crate::{
    SheprdWindow,
    browser::{Shown, Store},
};
use gpui::{Context, Window};
use std::time::Instant;

impl SheprdWindow {
    pub(super) fn poll_core_browser_requests(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.poll_remote_feedback(window, cx);
        self.track_presence(window, cx);
        let own = self.viewer.label();
        let now = presence::unix_now();
        for found in self.core_terminals.label_requests() {
            let Some(index) = self
                .endpoints
                .iter()
                .position(|endpoint| crate::browser::scope(endpoint) == found.scope)
            else {
                continue;
            };
            let Some(workspace) = cx
                .try_global::<Store>()
                .and_then(|store| store.get(found.tab))
                .map(|tab| tab.workspace_id.clone())
            else {
                continue;
            };
            let mut served = Vec::new();
            let mut left = Vec::new();
            for request in Request::all(&found.tokens) {
                if let super::Action::Feedback { wait_seconds } = request.action {
                    self.begin_remote_feedback(
                        &found.scope,
                        &found.terminal,
                        &request.id,
                        wait_seconds,
                        window,
                        cx,
                    );
                    continue;
                }
                let name = format!("{PREFIX}{}", request.id);
                let part = format!("{name}{PART}");
                let names = found
                    .tokens
                    .iter()
                    .map(|(token, _)| token)
                    .filter(|token| **token == name || token.starts_with(&part))
                    .cloned();
                // Of several windows showing the terminal, the one the
                // person used last opens the page; the others leave it, and
                // look again until it is gone or has waited too long for a
                // window that may have closed.
                if matches!(request.action, super::Action::Open { .. })
                    && !presence::elected(&own, &found.presence, now)
                    && !self.viewer.waited_out(
                        (
                            found.scope.as_str().to_owned(),
                            found.terminal.to_string(),
                            request.id.clone(),
                        ),
                        Instant::now(),
                    )
                {
                    left.extend(names);
                    continue;
                }
                served.extend(names);
                let key = SeenKey {
                    scope: found.scope.clone(),
                    workspace: workspace.clone(),
                    id: format!("{}:{}", found.terminal, request.id),
                    window: matches!(request.action, super::Action::Reload)
                        .then_some(window.window_handle().window_id().as_u64()),
                };
                let request = Request {
                    pane: Some(crate::chat::core_pane::key_on(
                        &crate::core_terminals::Host::Remote(found.scope.clone()),
                        &found.terminal,
                    )),
                    ..request
                };
                if cx.default_global::<Seen>().first(key) {
                    self.serve_remote_request(index, workspace.clone(), request, window, cx);
                }
            }
            if !left.is_empty() {
                self.core_terminals
                    .retry_requests(&found.scope, &found.terminal, &left);
            }
            if !served.is_empty() {
                self.core_terminals
                    .clear_labels(&found.scope, &found.terminal, served);
            }
        }
    }

    /// Labels other hosts' terminals in the workspace this window shows,
    /// while the person uses it, and notes the labels windows elsewhere put
    /// on this computer's core.
    fn track_presence(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.core_terminals.observe_viewers();
        let now = Instant::now();
        if !self.viewer.due(window.is_window_active(), now) {
            return;
        }
        self.viewer.announced(now);
        let Some(group) = self.active_group() else {
            return;
        };
        let Shown::Page(tab) = self.group_shown(group, cx) else {
            return;
        };
        let Some(store) = cx.try_global::<Store>() else {
            return;
        };
        let Some(front) = store.get(tab) else {
            return;
        };
        let targets = self.core_terminals.presence_targets(|id| {
            store.get(id).is_some_and(|tab| {
                tab.workspace_id == front.workspace_id && tab.scope == front.scope
            })
        });
        self.core_terminals.announce(
            targets,
            self.viewer.label(),
            presence::unix_now().to_string(),
        );
    }
}
