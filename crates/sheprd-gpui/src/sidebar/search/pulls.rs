//! The pull requests a space holds, so a search for `2206` or `#2206` finds
//! where it is worked on: the one of its branch, as its row shows, the last
//! one a closed space had, and those its chats worked on. All of it is
//! already known here; typing asks neither GitHub nor a host.

use super::find;
use crate::{
    SheprdWindow,
    chat::Surface,
    core_terminals::Host,
    pull_request::{View, number_query},
};
use gpui::App;
use sheprd_chat_protocol::PullRequestAction;
use sheprd_session::Session;
use std::{collections::HashMap, ops::Range};

/// A pull request a space holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pull {
    pub(crate) number: u64,
    /// Empty when only its number is known.
    pub(crate) title: String,
}

impl Pull {
    /// `#2206 Title`, as a result reads.
    pub(crate) fn text(&self) -> String {
        format!("#{} {}", self.number, self.title)
            .trim_end()
            .to_owned()
    }

    /// Where `query` matches [`Self::text`]: the start of the number for a
    /// number, else the title.
    pub(super) fn find(&self, query: &str) -> Option<Range<usize>> {
        let number = self.number.to_string();
        if let Some(digits) = number_query(query) {
            return number.starts_with(digits).then(|| 0..1 + digits.len());
        }
        let title = number.len() + 2;
        find(&self.title, query).map(|range| title + range.start..title + range.end)
    }
}

/// Each space's pull requests, by its id on one host.
pub(crate) type Pulls = HashMap<String, Vec<Pull>>;

impl SheprdWindow {
    /// What the spaces of `session`, as the sidebar lists them for the host
    /// at `index`, hold.
    pub(crate) fn space_pulls(&self, index: usize, session: &Session, cx: &App) -> Pulls {
        let mut pulls = Pulls::new();
        let mut add = |workspace: &str, pull: Pull| {
            let held = pulls.entry(workspace.to_owned()).or_default();
            if !held.iter().any(|known| known.number == pull.number) {
                held.push(pull);
            }
        };
        let view: Option<View> = self.endpoint_pr_view(index);
        let scope = self.endpoints.get(index).map(crate::browser::scope);
        let closed = cx.try_global::<crate::browser::Store>().zip(scope.as_ref());
        for workspace in &session.workspaces {
            if let Some(view) = &view
                && let Some(pr) = self.cached_workspace_pr(view, workspace)
            {
                add(
                    &workspace.id,
                    Pull {
                        number: pr.number,
                        title: pr.title,
                    },
                );
            } else if let Some((store, scope)) = closed
                && let Some(pr) = store
                    .closed_project(scope, &workspace.id)
                    .and_then(|project| project.pr.as_ref())
            {
                add(
                    &workspace.id,
                    Pull {
                        number: pr.number,
                        title: pr.title.clone(),
                    },
                );
            }
        }
        for chat in self.chats.panes() {
            let pane = match &chat.target.surface {
                Surface::Herdr if index == self.selected_endpoint => chat.target.pane_id.as_str(),
                Surface::Core(terminal) if self.core_host() == Some(index) => terminal.as_str(),
                Surface::RemoteCore {
                    host: Host::Remote(host),
                    terminal,
                } if self.endpoints[index].id == host.as_str() => terminal.as_str(),
                _ => continue,
            };
            let Some(agent) = session.agents.iter().find(|agent| agent.pane == pane) else {
                continue;
            };
            for pull in &chat.session.transcript().pull_requests {
                // One it only read says nothing of where the work is.
                if pull
                    .actions
                    .iter()
                    .all(|action| *action == PullRequestAction::Viewed)
                    && !pull.actions.is_empty()
                {
                    continue;
                }
                add(
                    &agent.workspace,
                    Pull {
                        number: pull.number,
                        title: String::new(),
                    },
                );
            }
        }
        pulls
    }
}
