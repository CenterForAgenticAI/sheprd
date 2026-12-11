//! `review-service`: the review services Sheprd reads findings from, and
//! checking a server against the review protocol before adding it.
use super::{Args, CliError, unknown};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewServiceCommand {
    /// The configured services, and which have a credential.
    List,
    /// Run the conformance checks against `url`, here, without the app.
    Check {
        url: String,
        /// The API key to use; read from `SHEPRD_REVIEW_API_KEY` when absent.
        api_key: Option<String>,
        /// A pull request the server knows, for the findings and review checks.
        pr: Option<String>,
        /// Queue a real review on `pr`.
        trigger: bool,
        tenant: Option<String>,
    },
}

pub(super) fn command(args: &mut Args) -> Result<ReviewServiceCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ReviewServiceCommand::List);
    };
    Ok(match verb.to_str() {
        Some("list") => ReviewServiceCommand::List,
        Some("check") => ReviewServiceCommand::Check {
            api_key: args.text_option("--api-key")?,
            pr: args.text_option("--pr")?,
            trigger: args.flag("--trigger"),
            tenant: args.text_option("--tenant")?,
            url: args.required_text("URL")?,
        },
        _ => return Err(unknown("review-service", verb)),
    })
}
