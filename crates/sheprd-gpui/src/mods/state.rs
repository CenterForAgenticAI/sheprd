//! The state mods read, built from what the window already holds: each
//! listed host's sessions, Herdr 1's and on this computer Herdr 2's. Usage and the pull request are not offered yet,
//! so those topics read as empty.

use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        rail_folds::RailSection,
        view::rail::{
            activity::{Group, elapsed, running_detail},
            short_path,
        },
    },
    notifications::safe_text,
    pull_request::Tone as PrTone,
    state::ConnectionStatus,
};
use gpui::App;
use sheprd_chat_protocol::{Activity, ActivityState, PlanStatus};
use sheprd_client::protocol::AgentStatus as WireStatus;
use sheprd_mods::{
    Agent, AgentStatus, Chat, ChatActivity, ChatActivityState, ChatChangedFile, ChatPlanItem,
    ChatPlanStatus, ChatPullRequest, Focus, Host, State, Tab, Workspace,
};

impl SheprdWindow {
    pub(crate) fn mods_state(&self, cx: &App) -> State {
        let mut state = State::default();
        // A kept workspace's tabs are the app's: the one shown is the
        // active group's.
        let kept_tab = self
            .kept_in_front()
            .and_then(|_| self.group_pick(self.active_group()?))
            .and_then(|pick| match pick {
                crate::browser::Pick::Page(tab) => Some(tab.number().to_string()),
                _ => None,
            });
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if !endpoint.enabled {
                continue;
            }
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            state.hosts.push(Host {
                id: endpoint.id.clone(),
                name: endpoint.label.clone(),
                connected: matches!(live.status, ConnectionStatus::Connected),
            });
            // Herdr 1's workspaces, then those the app keeps for Herdr 2.
            let sessions = self.sessions(index);
            let selected = index == self.selected_endpoint;
            // The selected host's front is the window's; another host's is
            // the workspace its Herdr 1 reports focused.
            let front = if selected {
                self.browser_key().map(|(_, workspace)| workspace)
            } else {
                sessions
                    .herdr_1
                    .as_ref()
                    .and_then(|session| session.focused.clone())
            };
            for workspace in sessions.workspaces() {
                let in_front = front.as_deref() == Some(workspace.id.as_str());
                let shown = in_front.then_some(kept_tab.as_deref()).flatten();
                state.workspaces.push(Workspace {
                    id: workspace.id.clone(),
                    host: endpoint.id.clone(),
                    name: workspace.label.clone(),
                    focused: in_front,
                    tabs: workspace
                        .tabs
                        .iter()
                        .map(|tab| Tab {
                            id: tab.id.clone(),
                            name: tab.label.clone(),
                            focused: tab.focused || shown == Some(tab.id.as_str()),
                        })
                        .collect(),
                });
            }
            state.agents.extend(sessions.agents().map(|agent| Agent {
                id: agent.pane.clone(),
                host: endpoint.id.clone(),
                workspace: agent.workspace.clone(),
                name: agent.name.clone(),
                status: status(agent.status),
            }));
            if selected {
                let workspace = front.as_deref().and_then(|id| sessions.workspace(id));
                // A kept workspace's tabs are the app's; Herdr 1 names its own.
                let tab = match self.kept_in_front() {
                    Some(_) => kept_tab.clone(),
                    None => live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_tab_id.clone()),
                };
                state.focus = Some(Focus {
                    host: endpoint.id.clone(),
                    workspace: front.clone(),
                    tab,
                    name: workspace.map(|workspace| workspace.label.clone()),
                    path: workspace
                        .map(|workspace| workspace.cwd.clone())
                        .filter(|path| !path.is_empty()),
                });
            }
        }
        let focused_pane = self.focused_chat_pane_id();
        if let Some(chat) = focused_pane
            .as_deref()
            .and_then(|pane_id| self.chats.pane(pane_id))
            .filter(|chat| chat.available())
        {
            state.chat = Some(self.chat_mod_state(chat, crate::chat::now_ms(), cx));
        }
        state
    }

    /// The focused pane ID when a chat is active in it.
    pub(crate) fn focused_chat_pane_id(&self) -> Option<String> {
        let pane_id = self
            .live
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.focused_pane_id.as_deref());
        if let Some(pane_id) = pane_id
            && self.chats.pane(pane_id).is_some_and(ChatPane::available)
        {
            return Some(pane_id.to_owned());
        }
        self.chats
            .panes()
            .find(|chat| chat.available())
            .map(|chat| chat.target.pane_id.clone())
    }

    /// Builds the read-only [`sheprd_mods::Chat`] snapshot for one chat pane.
    pub(crate) fn chat_mod_state(&self, chat: &ChatPane, now_ms: u64, cx: &App) -> Chat {
        let transcript = chat.session.transcript();
        let convert_group = |section: RailSection| -> Vec<ChatActivity> {
            let group = Group::of(transcript, section);
            group
                .running
                .into_iter()
                .chain(group.ended)
                .map(|item| chat_activity(item, transcript, now_ms))
                .collect()
        };
        Chat {
            pane: chat.target.pane_id.clone(),
            busy: transcript.running().total() > 0,
            read_only: transcript.read_only,
            plan: transcript
                .plan
                .iter()
                .map(|step| ChatPlanItem {
                    content: safe_text(&step.content, 300),
                    status: match step.status {
                        PlanStatus::Pending => ChatPlanStatus::Pending,
                        PlanStatus::InProgress => ChatPlanStatus::InProgress,
                        PlanStatus::Completed => ChatPlanStatus::Completed,
                    },
                })
                .collect(),
            subagents: convert_group(RailSection::Subagents),
            shells: convert_group(RailSection::Shells),
            monitors: convert_group(RailSection::Monitors),
            tasks: convert_group(RailSection::Tasks),
            changed: chat
                .prepared
                .changed()
                .iter()
                .map(|diff| ChatChangedFile {
                    path: diff.path.clone(),
                    short_path: safe_text(short_path(&diff.path), 200),
                    added: diff.lines.map(|lines| lines.added),
                    removed: diff.lines.map(|lines| lines.removed),
                })
                .collect(),
            pull_requests: transcript
                .pull_requests
                .iter()
                .rev()
                .map(|pull| {
                    let known = self.chat_pull_request_known(pull, cx);
                    let title = known.title.unwrap_or_else(|| pull.repo.clone());
                    ChatPullRequest {
                        number: pull.number,
                        title: safe_text(&title, 200),
                        repo: safe_text(&pull.repo, 200),
                        url: pull.url.clone(),
                        tone: known.tone.map(pr_tone_name),
                    }
                })
                .collect(),
        }
    }
}

fn chat_activity(
    activity: &Activity,
    transcript: &sheprd_chat_protocol::Transcript,
    now_ms: u64,
) -> ChatActivity {
    ChatActivity {
        call_id: activity.call_id.clone(),
        label: safe_text(&activity.label, 200),
        detail: activity
            .is_running()
            .then(|| running_detail(activity, transcript))
            .flatten(),
        state: match activity.state {
            ActivityState::Running => ChatActivityState::Running,
            ActivityState::Finished => ChatActivityState::Finished,
            ActivityState::Failed => ChatActivityState::Failed,
            ActivityState::Killed => ChatActivityState::Killed,
        },
        elapsed: elapsed(activity, now_ms),
        stoppable: activity.stoppable,
    }
}

fn pr_tone_name(tone: PrTone) -> String {
    match tone {
        PrTone::Ready => "success",
        PrTone::Merged => "accent",
        PrTone::Waiting | PrTone::Queued | PrTone::Held => "warning",
        PrTone::Attention => "attention",
        PrTone::Muted => "muted",
    }
    .to_owned()
}

fn status(status: WireStatus) -> AgentStatus {
    match status {
        WireStatus::Working => AgentStatus::Working,
        WireStatus::Blocked => AgentStatus::Blocked,
        WireStatus::Done => AgentStatus::Done,
        WireStatus::Idle | WireStatus::Unknown => AgentStatus::Idle,
    }
}
