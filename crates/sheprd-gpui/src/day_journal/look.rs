//! What the journal reads of a window, a chat, and a pull request.

use crate::{
    SheprdWindow,
    browser::{Location, Shown, Store, TabId},
    chat::chats::ChatPane,
    pull_request::{Outcome, PullRequest, ReviewDecision, State},
    window::history::Stop,
};
use gpui::{App, Window};
use sheprd_chat_protocol::Command;
use sheprd_github::pr_actions::{Action, Landing};
use sheprd_traces::day::{Group, Place, Pull, Scroll, View};

pub(super) struct Look {
    pub(super) window: u64,
    pub(super) place: Option<Place>,
    pub(super) view: View,
    pub(super) scroll: Option<Scroll>,
}

impl SheprdWindow {
    pub(super) fn day_look(&self, window: &Window, cx: &App) -> Look {
        let stop = self.current_stop(Some(window), cx);
        let size = window.bounds().size;
        Look {
            window: window.window_handle().window_id().as_u64(),
            scroll: stop.as_ref().and_then(|stop| self.day_scroll(stop, cx)),
            place: stop.map(|stop| self.day_place(stop, cx)),
            view: View {
                width: f32::from(size.width).round(),
                height: f32::from(size.height).round(),
                fullscreen: window.is_fullscreen(),
                sidebar: self.sidebar_visible,
                sidebar_width: self.sidebar_width.map(f32::round),
                groups: self
                    .group_slots()
                    .into_iter()
                    .map(|slot| Group {
                        // The settled share, not one bent by an animation.
                        share: self.layout().map_or(1., |layout| layout.share(slot.id)),
                        tab: match self.group_shown(slot.id, cx) {
                            Shown::Page(tab) => Some(u64::from(tab).to_string()),
                            Shown::Terminal | Shown::Elsewhere(_) | Shown::Empty => None,
                        },
                    })
                    .collect(),
            },
        }
    }

    fn day_place(&self, stop: Stop, cx: &App) -> Place {
        let shows = |shows: &str| Place {
            shows: shows.to_owned(),
            ..Place::default()
        };
        match stop {
            Stop::Activity(panel) => Place {
                name: Some(panel.name().to_owned()),
                ..shows("section")
            },
            Stop::ModApp(name) => Place {
                name: Some(name),
                ..shows("mod")
            },
            Stop::HerdrPane { endpoint, pane, .. } => {
                let snapshot = self
                    .endpoint_live(&endpoint)
                    .and_then(|live| live.snapshot.as_deref());
                let found =
                    snapshot.and_then(|snapshot| snapshot.panes.iter().find(|p| p.pane_id == pane));
                let mut place = self.day_workspace(
                    shows("pane"),
                    endpoint,
                    found.map(|pane| pane.workspace_id.clone()),
                );
                place.tab = found.map(|pane| pane.tab_id.clone());
                // Its Herdr says where each pane is, not each workspace.
                place.folder = found.and_then(|pane| pane.cwd.clone());
                self.day_chat(place, pane)
            }
            Stop::CorePane {
                endpoint,
                workspace,
                tab,
                terminal,
            } => {
                let key = self.core_chat_key(tab, &terminal);
                let place = Place {
                    tab: Some(u64::from(tab).to_string()),
                    ..self.day_workspace(shows("terminal"), endpoint, Some(workspace))
                };
                self.day_chat(place, key)
            }
            Stop::CoreShell { endpoint, terminal } => Place {
                host: Some(endpoint),
                pane: Some(terminal.to_string()),
                ..shows("shell")
            },
            Stop::PageTab {
                endpoint,
                workspace,
                tab,
            } => Place {
                tab: Some(u64::from(tab).to_string()),
                ..self.day_workspace(shows(tab_kind(tab, cx)), endpoint, Some(workspace))
            },
            Stop::KeptWorkspace {
                endpoint,
                workspace,
            } => self.day_workspace(shows("workspace"), endpoint, Some(workspace)),
            Stop::Workspaces => shows("workspaces"),
        }
    }

    /// `place` in `workspace`, with the name and folder that tell what it
    /// was once it is closed.
    fn day_workspace(&self, place: Place, host: String, workspace: Option<String>) -> Place {
        let id = workspace.as_deref();
        Place {
            label: id.and_then(|id| self.workspace_label_for(&host, id)),
            folder: id.and_then(|id| {
                let endpoint = self.endpoints.iter().find(|known| known.id == host)?;
                let session = self
                    .core_terminals
                    .session_of(&crate::browser::scope(endpoint))?;
                let folder = session.workspace(id)?.cwd.clone();
                (!folder.is_empty()).then_some(folder)
            }),
            host: Some(host),
            workspace,
            ..place
        }
    }

    /// `place` at the pane chats know as `key`, with the chat shown over it.
    fn day_chat(&self, place: Place, key: String) -> Place {
        let (chat, session) = self
            .chats
            .shown(&key)
            .then(|| self.chats.pane(&key))
            .flatten()
            .and_then(thread)
            .map_or((None, None), |(chat, session)| (Some(chat), session));
        Place {
            pane: Some(key),
            chat,
            session,
            ..place
        }
    }

    fn day_scroll(&self, stop: &Stop, cx: &App) -> Option<Scroll> {
        let (key, core) = match stop {
            Stop::HerdrPane { pane, .. } => (pane.clone(), None),
            Stop::CorePane { tab, terminal, .. } => {
                (self.core_chat_key(*tab, terminal), Some((*tab, terminal)))
            }
            _ => return None,
        };
        if self.chats.shown(&key) {
            let chat = self.chats.pane(&key)?;
            return Some(Scroll::Chat {
                pane: key,
                entry: chat.reading_entry().map(|entry| entry.0),
            });
        }
        let (tab, terminal) = core?;
        let view = self.core_pane_view(tab)?.read(cx);
        (view.terminal() == terminal).then(|| Scroll::Terminal {
            pane: key,
            rows: view.rows_above_end(),
        })
    }
}

/// What a tab of the app's own holds, never its address or file.
fn tab_kind(tab: TabId, cx: &App) -> &'static str {
    let location = cx
        .try_global::<Store>()
        .and_then(|store| store.get(tab))
        .and_then(|tab| tab.location.as_ref());
    match location {
        None => "blank",
        Some(Location::Code { .. }) => "code",
        Some(Location::CoreTerminal { .. }) => "terminal",
        Some(Location::DemoJournal) => "demo_journal",
        Some(Location::Devices) => "devices",
        Some(Location::HostFile { .. } | Location::Local { .. }) => "file",
        Some(Location::Machine { .. } | Location::RemoteMachine { .. }) => "machine",
        Some(Location::Orchestrator { .. }) => "orchestrator",
        Some(Location::Review { .. }) => "review",
        Some(Location::Web { .. }) => "web",
    }
}

/// The chat's thread, and the session of the agent that holds it now.
pub(super) fn thread(chat: &ChatPane) -> Option<(String, Option<String>)> {
    let thread = chat.session.transcript().thread.as_ref()?;
    let agent = thread.segments.last();
    Some((
        thread.id.to_string(),
        agent.and_then(|segment| segment.session.clone()),
    ))
}

/// What the person did by sending `command`; `None` for what only keeps the
/// app in step, such as drafts.
pub(super) fn chat_action(command: &Command) -> Option<&'static str> {
    Some(match command {
        Command::Prompt { .. } | Command::DeliverPrompt { .. } => "prompt",
        Command::Answer { .. }
        | Command::AnswerQuestion { .. }
        | Command::AnswerWithFile { .. } => "answer",
        Command::Cancel => "stop",
        Command::EditQueued { .. } => "edit_queued",
        Command::RunCommand { .. } => "run_command",
        Command::SendNow { .. } => "send_now",
        Command::SetAutoAccept { .. } => "set_auto_accept",
        Command::SetMode { .. } => "set_mode",
        Command::SetOption { .. } => "set_option",
        Command::SetPrsReady { .. } => "set_prs_ready",
        Command::SetRole { .. } => "set_role",
        Command::StopActivity { .. } => "stop_activity",
        Command::SwitchAgent { .. } => "switch_agent",
        Command::Unqueue { .. } => "unqueue",
        _ => return None,
    })
}

pub(super) fn pull_action(action: &Action) -> &'static str {
    match action {
        Action::Comment(_) => "comment",
        Action::Dequeue => "dequeue",
        Action::Land(Landing::Queue) => "queue",
        Action::Land(Landing::Stack(_)) => "merge_stack",
        Action::Merge(_) => "merge",
        Action::RequestReview(_) => "request_review",
    }
}

pub(super) fn pull(pr: &PullRequest) -> Pull {
    Pull {
        url: pr.url.clone(),
        state: match pr.state {
            State::Closed => "closed",
            State::Merged => "merged",
            State::Open => "open",
            State::Unknown => "unknown",
        }
        .to_owned(),
        draft: pr.is_draft,
        queued: pr.is_in_merge_queue,
        checks: pr.checks_outcome().map(|outcome| {
            match outcome {
                Outcome::Failed => "failed",
                Outcome::Passed => "passed",
                Outcome::Pending => "pending",
                Outcome::Skipped => "skipped",
            }
            .to_owned()
        }),
        review: match pr.review_decision {
            ReviewDecision::Approved => Some("approved".to_owned()),
            ReviewDecision::ChangesRequested => Some("changes_requested".to_owned()),
            ReviewDecision::ReviewRequired => Some("required".to_owned()),
            ReviewDecision::None => None,
        },
    }
}
