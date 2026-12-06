//! What a notification about a Herdr 2 agent says, and its tag. The title
//! names the agent, the body its task over its place, as a Herdr 1 notice's
//! does. The app and the daemon both write it here, each through its own
//! catalog of the app's messages, so a banner reads the same whoever posts
//! it.

use crate::news::News;
use sheprd_backend::TerminalId;
use sheprd_client::text::safe_text;

/// Untrusted titles and labels are cut here, as a Herdr 1 notice's are.
pub const TEXT_LIMIT: usize = 160;
/// A host's label is cut here before it leads the place line.
pub const HOST_LIMIT: usize = 80;
/// What starts the tag of a notification about a herdr-core terminal.
const CORE_TAG: &str = "herdr-core:";

/// The hidden argument that makes the app's executable post one
/// notification read as JSON from its input, and exit. On macOS only the
/// app's own executable may post as the app; Windows names its toasts after
/// it too.
pub const POST_HELPER: &str = "__notification-post";

/// A notification as the daemon hands it to the app's executable.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Notification {
    pub tag: String,
    pub title: String,
    pub body: String,
}

impl Notification {
    /// The largest one the app reads, well above any the daemon writes.
    pub const MAX_BYTES: usize = 16 * 1024;
}

/// The messages a notification is written with, in the reader's language.
pub trait Localize {
    /// Message `id` with its string arguments.
    fn message(&self, id: &str, args: &[(&str, &str)]) -> String;
}

/// The tag of `terminal`'s notification: one per terminal, so a newer change
/// replaces an older one where the platform supports it, whoever posted it.
pub fn tag(terminal: &TerminalId) -> String {
    format!("{CORE_TAG}{terminal}")
}

/// The terminal a tag [`tag`] wrote names; `None` for any other tag.
pub fn terminal_of(tag: &str) -> Option<TerminalId> {
    TerminalId::new(tag.strip_prefix(CORE_TAG)?).ok()
}

/// The title of `news` about `agent`.
pub fn title(news: News, agent: &str, localize: &impl Localize) -> String {
    let id = match news {
        News::NeedsYou => "core-notifications-needs-you",
        News::Finished => "core-notifications-finished",
    };
    localize.message(id, &[("agent", agent)])
}

/// What a notification calls an agent that reports no name.
pub fn unnamed_agent(localize: &impl Localize) -> String {
    localize.message("core-notifications-agent", &[])
}

/// The body's lines: the terminal's own title, when it says more than the
/// agent's name, over the agent's place.
pub fn text(task: Option<&str>, agent: &str, place: Option<&str>) -> Option<String> {
    let task = task
        .map(|task| safe_text(task, TEXT_LIMIT))
        .map(|task| task.trim().to_owned())
        .filter(|task| !task.is_empty() && task != agent);
    match (task, place) {
        (Some(task), Some(place)) => Some(format!("{task}\n{place}")),
        (Some(text), None) => Some(text),
        (None, Some(place)) => Some(place.to_owned()),
        (None, None) => None,
    }
}

/// Where an agent works: its tab's workspace, and the tab's title when it
/// has one.
pub fn place(workspace: Option<&str>, tab: Option<&str>) -> Option<String> {
    let tab = tab.map(str::trim).filter(|title| !title.is_empty());
    let place = match (workspace, tab) {
        (Some(workspace), Some(tab)) => format!("{workspace} · {tab}"),
        (Some(workspace), None) => workspace.to_owned(),
        (None, Some(tab)) => tab.to_owned(),
        (None, None) => return None,
    };
    Some(safe_text(&place, TEXT_LIMIT))
}

/// The host leads the body's last line, which names the agent's place, so
/// the task above it stays visible in a two-line banner.
pub fn body(label: Option<&str>, body: Option<&str>) -> String {
    match (label, body) {
        (Some(label), Some(body)) => match body.rsplit_once('\n') {
            Some((task, place)) => format!("{task}\n{label} · {place}"),
            None => format!("{label} · {body}"),
        },
        (Some(text), None) | (None, Some(text)) => text.to_owned(),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
