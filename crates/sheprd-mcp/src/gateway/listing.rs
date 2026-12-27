//! What a person reads about a server's tools before letting agents use them.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Long enough for any useful summary. Some servers put a manual here.
const DESCRIPTION: usize = 2000;

/// One tool as its server describes it. Nothing here is verified.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDetail {
    /// The upstream name, without the server in front.
    pub name: String,
    pub title: Option<String>,
    pub description: String,
    /// Whether the server says the tool only reads. None if it does not say.
    pub read_only: Option<bool>,
}
impl ToolDetail {
    pub(super) fn new(name: &str, item: &Value) -> Self {
        let hints = &item["annotations"];
        let text = item["description"].as_str().unwrap_or_default().trim();
        let mut description: String = text.chars().take(DESCRIPTION).collect();
        if description.len() < text.len() {
            description.push('…');
        }
        Self {
            name: name.to_owned(),
            title: item["title"]
                .as_str()
                .or_else(|| hints["title"].as_str())
                .map(|title| title.chars().take(200).collect()),
            description,
            // Only a tool that changes something has a use for the second.
            read_only: hints["readOnlyHint"]
                .as_bool()
                .or_else(|| hints["destructiveHint"].is_boolean().then_some(false)),
        }
    }
}

/// The tools that only read, then those that can write. None if the server
/// marks none of them. Once it marks some, the rest count as writing, which is
/// what the protocol says to assume.
pub fn by_access(tools: &[ToolDetail]) -> Option<(Vec<&ToolDetail>, Vec<&ToolDetail>)> {
    tools
        .iter()
        .any(|tool| tool.read_only.is_some())
        .then(|| tools.iter().partition(|tool| tool.read_only == Some(true)))
}
