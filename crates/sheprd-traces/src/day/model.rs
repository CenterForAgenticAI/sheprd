//! What a day's file holds. Readers meet files newer builds wrote: a kind of
//! event or place this build does not know reads as `Unknown`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Entry {
    /// Unix milliseconds.
    pub at: i64,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// Recording began: the app started, or the setting was turned on.
    Started { version: String },
    /// Recording ended in good order. Without it, the app was killed.
    Stopped,
    /// The app window in front, or none while the person is in another app.
    Active { window: Option<u64> },
    /// What a window shows changed.
    Place { window: u64, place: Place },
    /// A window's size or layout changed.
    View { window: u64, view: View },
    /// The pane in use was scrolled, or another came into use.
    Scroll { window: u64, scroll: Scroll },
    /// A command ran, from a shortcut, a menu, or the palette.
    Command { window: u64, name: String },
    /// Something was sent to a chat; `action` says what, never its text.
    Chat {
        action: String,
        /// The pane the chat is over, as [`Place::pane`] names it.
        pane: String,
        /// Its thread; absent for a new chat's first prompt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// The person asked GitHub for something on a pull request.
    PullAction { action: String, url: String },
    /// A pull request as Sheprd last read it, first seen or changed.
    Pull(Pull),
    /// Windows, tabs, notes, hosts, and cloud batches, as `sheprd events`
    /// names them.
    App {
        name: String,
        subject: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

impl Event {
    /// The names `kind` takes, for filters.
    pub const KINDS: &[&str] = &[
        // keep-sorted start
        "active",
        "app",
        "chat",
        "command",
        "place",
        "pull",
        "pull_action",
        "scroll",
        "started",
        "stopped",
        "view",
        // keep-sorted end
    ];

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Active { .. } => "active",
            Self::App { .. } => "app",
            Self::Chat { .. } => "chat",
            Self::Command { .. } => "command",
            Self::Place { .. } => "place",
            Self::Pull(_) => "pull",
            Self::PullAction { .. } => "pull_action",
            Self::Scroll { .. } => "scroll",
            Self::Started { .. } => "started",
            Self::Stopped => "stopped",
            Self::Unknown => "unknown",
            Self::View { .. } => "view",
        }
    }
}

/// Where a window is. `shows` is `section` for an activity bar section,
/// `mod`, `pane`, `shell`, `workspace`, `workspaces`, or for a tab of the
/// app's own what it holds, such as `terminal`, `web`, or `review`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Place {
    pub shows: String,
    /// The section's or mod's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The workspace's name in the sidebar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The workspace's folder on its host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    /// The chat shown over the pane: its thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// The chat's agent session, as Traces knows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct View {
    pub width: f32,
    pub height: f32,
    pub fullscreen: bool,
    pub sidebar: bool,
    /// Its width once dragged; absent at the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f32>,
    /// The editor groups side by side, left to right.
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Group {
    /// Its share of the row's width.
    pub share: f32,
    /// The app's tab it shows; absent for a Herdr terminal or nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
}

/// How far the pane in use is scrolled.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "in", rename_all = "snake_case")]
pub enum Scroll {
    /// The transcript entry at the top of the view; absent while it follows
    /// the newest.
    Chat {
        pane: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entry: Option<u64>,
    },
    /// Rows up from the newest output.
    Terminal { pane: String, rows: u64 },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Pull {
    pub url: String,
    /// `open`, `closed`, or `merged`.
    pub state: String,
    pub draft: bool,
    /// Waiting in the merge queue.
    pub queued: bool,
    /// `passed`, `failed`, or `pending`; absent when none report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<String>,
    /// `approved`, `changes_requested`, or `required`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
}

/// Keeps the last value seen under each key, to tell what changed.
#[derive(Debug)]
pub struct Change<K, V>(Vec<(K, V)>);

impl<K, V> Default for Change<K, V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: PartialEq, V: PartialEq> Change<K, V> {
    /// Whether `value` differs from the last one under `key`, which it
    /// replaces. The first is a change.
    pub fn see(&mut self, key: K, value: V) -> bool {
        match self.0.iter_mut().find(|(known, _)| *known == key) {
            Some((_, last)) if *last == value => false,
            Some((_, last)) => {
                *last = value;
                true
            }
            None => {
                self.0.push((key, value));
                true
            }
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        self.0.retain(|(key, _)| keep(key));
    }
}
