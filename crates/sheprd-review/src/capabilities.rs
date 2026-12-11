//! What a review service offers, read from the MCP tools it lists, so Sheprd
//! hides what a server lacks (the Review button, security findings) instead
//! of showing errors. The tiers match the review service skill and
//! `sheprd review-service check`.

/// Tools each tier needs. A server offers a tier when it lists every one.
pub const TIER_ACCOUNT: &[&str] = &["get_me"];
pub const TIER_FINDINGS: &[&str] = &["get_merge_request", "list_merge_request_comments"];
pub const TIER_REVIEWS: &[&str] = &[
    "trigger_code_review",
    "list_code_reviews",
    "get_code_review",
];
pub const TIER_SECURITY: &[&str] = &["list_analytics_findings"];

/// The neutral name of comment search; Greptile calls it
/// [`GREPTILE_SEARCH_COMMENTS`], which stays accepted.
pub const SEARCH_COMMENTS: &str = "search_review_comments";
pub const GREPTILE_SEARCH_COMMENTS: &str = "search_greptile_comments";

/// What a service offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// `get_me`: the account Settings shows.
    pub account: bool,
    /// Pull request findings for the right pane.
    pub findings: bool,
    /// Queuing reviews and following their progress.
    pub reviews: bool,
    /// Repository-wide and security findings.
    pub security: bool,
    /// The comment search tool's name, when offered.
    pub search_comments: Option<&'static str>,
    /// `list_repositories`.
    pub repositories: bool,
    /// Whether these came from `tools/list` rather than being assumed.
    pub listed: bool,
}

impl Capabilities {
    /// Everything, assumed for a server that does not answer `tools/list`
    /// (each call then reports its own error, as before capabilities).
    pub fn assumed() -> Self {
        Self {
            account: true,
            findings: true,
            reviews: true,
            security: true,
            search_comments: Some(GREPTILE_SEARCH_COMMENTS),
            repositories: true,
            listed: false,
        }
    }

    /// What a server listing `tools` offers.
    pub fn from_tools<S: AsRef<str>>(tools: &[S]) -> Self {
        let has = |name: &str| tools.iter().any(|tool| tool.as_ref() == name);
        let all = |tier: &[&str]| tier.iter().all(|name| has(name));
        let search_comments = [SEARCH_COMMENTS, GREPTILE_SEARCH_COMMENTS]
            .into_iter()
            .find(|name| has(name));
        Self {
            account: all(TIER_ACCOUNT),
            findings: all(TIER_FINDINGS),
            reviews: all(TIER_REVIEWS),
            security: all(TIER_SECURITY),
            search_comments,
            repositories: has("list_repositories"),
            listed: true,
        }
    }

    /// Tools of `tier` the server does not list.
    pub fn missing<'a, S: AsRef<str>>(tools: &[S], tier: &[&'a str]) -> Vec<&'a str> {
        tier.iter()
            .copied()
            .filter(|name| !tools.iter().any(|tool| tool.as_ref() == *name))
            .collect()
    }
}
